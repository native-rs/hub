"""Resolve the offline bundle in the CI checkout; never modify a user's installation."""
import hashlib
import json
import re
import urllib.request
from functools import lru_cache
from pathlib import Path

NAMES = ("Path", "Flow", "Run", "Srez", "Clip", "Pack", "Peek", "Find", "Disk")
TOOLS = {"Peek", "Find", "Disk"}
VERSION = r"(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}"


def version(text):
    if not re.fullmatch(VERSION, text):
        raise ValueError(text)
    return tuple(map(int, text.split(".")))


@lru_cache(maxsize=None)
def releases(repo):
    request = urllib.request.Request(
        f"https://api.github.com/repos/native-rs/{repo}/releases?per_page=100",
        headers={"User-Agent": "native-hub-bundle", "Accept": "application/vnd.github+json"},
    )
    with urllib.request.urlopen(request, timeout=45) as response:
        return json.load(response)


def resolve(app, feed):
    pattern = re.compile(rf"{app}-Preview-Setup-({VERSION})-x64\.exe")
    candidates = []
    for release in feed:
        tag = release["tag_name"]
        if release["draft"] or not release["prerelease"]:
            continue
        if app in TOOLS or app == "Path":
            if tag != "v0.3.5" and not re.fullmatch("light-v" + VERSION, tag):
                continue
        elif not re.fullmatch("v" + VERSION, tag):
            continue
        matches = [(a, pattern.fullmatch(a["name"])) for a in release["assets"]]
        matches = [(a, m[1]) for a, m in matches if m]
        if len(matches) > 1:
            raise ValueError(f"Ambiguous installers for {app} in {tag}")
        if not matches:
            continue
        asset, v = matches[0]
        if app not in TOOLS and tag not in ("v" + v, "light-v" + v):
            raise ValueError(f"Version mismatch in {tag}")
        candidates.append((version(v), version(tag.split("v")[-1]), asset, v, tag))
    if not candidates:
        raise ValueError(f"No public preview for {app}")
    _, _, asset, v, tag = max(candidates, key=lambda x: x[:2])
    if (asset["state"] != "uploaded" or not 0 < asset["size"] <= 512 * 1024**2
            or not re.fullmatch("sha256:[0-9a-f]{64}", asset.get("digest") or "")):
        raise ValueError(f"Invalid asset for {app} in {tag}")
    return {"version": v, "file": asset["name"], "size": asset["size"],
            "sha256": asset["digest"][7:]}, tag


def build():
    index = Path("packages.json")
    recipe = Path("setup-preview.nsi")
    source = recipe.read_text(encoding="utf-8")
    original = json.loads(index.read_text(encoding="utf-8"))
    catalog = {}
    folder = Path("dist/packages")
    folder.mkdir(parents=True, exist_ok=True)
    for app in NAMES:
        key = "native." + app.lower()
        repo = "path" if app in TOOLS else app.lower()
        item, tag = resolve(app, releases(repo))
        previous = original[key]
        if version(item["version"]) < version(previous["version"]):
            raise ValueError(f"Refusing a downgrade for {app}")
        name = item["file"]
        dest = folder / name
        url = f"https://github.com/native-rs/{repo}/releases/download/{tag}/{name}"
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read(item["size"] + 1)
        if len(data) != item["size"] or hashlib.sha256(data).hexdigest() != item["sha256"]:
            raise ValueError(f"Checksum mismatch: {name}")
        dest.write_bytes(data)
        old = previous["file"]
        if source.count(old) != 2:
            raise ValueError(f"Unexpected setup recipe for {old}")
        if old != name:
            source = source.replace(old, name)
            line = f'  File "dist\\packages\\{name}"'
            source = source.replace(line, f'  Delete "$INSTDIR\\packages\\{old}"\n' + line)
        print(name, item["sha256"], flush=True)
        catalog[key] = item
    recipe.write_text(source, encoding="utf-8")
    index.write_text(json.dumps(catalog, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    build()
