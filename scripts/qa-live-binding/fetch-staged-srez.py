"""Only inside disposable CI: verify and unpack official, pre-publication test input.
No aliases, installer search, latest selection, execution or uploads. This is not Hub code.
"""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import urllib.error
import urllib.request
import zipfile

REPO = "native-rs/srez"
RID = 1491166455
RUN = 50635189465
COMMIT = "a5179f58e7db8d1131dad91f0d8b491f97d3d26c"
HELD = 490083387
TAG = "v0.1.26"
DIGEST = lambda b: hashlib.sha256(b).hexdigest()
SPEC = {
    # held asset ID/bytes/sha; archive ID/sha/name; exact Windows evidence archive
    "native": ("Srez-Preview-Setup-0.1.26-x64.exe", 910976015, 16617243,
               "0c13849d57fc374f4abb91d6716a009c241fb4003eea8e1f3bb312b12c4d5ace",
               17369233648, "81ddc65e5629633624050dbc8722a20b4feed8958de3de03c79459af4b836072", "preview-setup",
               17370216379, "ab3e473e6c9e90fa9143510513a59dd5a31072a1d6dc6c96c83e13b1884f01ca", "evidence-srez-native-binding-upgrade-current"),
    "msi": ("Srez-0.1.26-x64.msi", 910976019, 16389632,
            "ad61559dc32fdf8e8f1dacb16ba67829a645feb25090508135a0162af23d7028",
            17369946461, "2e4f44fadf6e7a726861631bd34a1de4b72dfa1f576b596ffc86b5cae2e5939c", "srez-windows",
            17370245502, "3b97d1f4054d78070ba6b16121b1fdaaf2ae29c41cbb82f27556595e5d153789", "evidence-srez-msi-binding-clean"),
    "exe": ("SrezSetup-0.1.26-x64.exe", 910976020, 17655808,
            "154aa8644c3d8553513d3f27399a7fb72c97acc8a51dff8d14b8e70259746f45",
            17369946461, "2e4f44fadf6e7a726861631bd34a1de4b72dfa1f576b596ffc86b5cae2e5939c", "srez-windows",
            17369464904, "3af3c960c26e0df4c7c8656a60d54c5554aaaa91722e5bb8318534f1329273cd", "evidence-srez-exe-lifecycle-fresh"),
}


def need(ok):
    if not ok:
        raise SystemExit("Unrecognised official test evidence; stopped before installation")


def api(route):
    return subprocess.check_output(["gh", "api", f"repos/{REPO}{route}"])


def archive(aid, digest, name):
    route = f"/actions/artifacts/{aid}"
    meta = json.loads(api(route))
    need(meta["id"] == aid and not meta["expired"] and meta["name"] == name
         and meta["digest"] == "sha256:" + digest and meta["size_in_bytes"] <= 48 * 1024**2
         and meta["workflow_run"]["id"] == RUN and meta["workflow_run"]["repository_id"] == RID
         and meta["workflow_run"]["head_sha"] == COMMIT)
    data = api(route + "/zip")
    need(len(data) == meta["size_in_bytes"] and DIGEST(data) == digest)
    return zipfile.ZipFile(io.BytesIO(data))


def sole_json(z):
    files = z.infolist()
    need(len(files) == 1 and files[0].filename.endswith(".json") and 0 < files[0].file_size <= 32768)
    return json.loads(z.read(files[0]))


def public_bytes(url, limit, missing_ok=False):
    request = urllib.request.Request(url, headers={"User-Agent": "native-hub-windows-release-qa"})
    try:
        with urllib.request.urlopen(request, timeout=90) as response:
            data = response.read(limit + 1)
    except urllib.error.HTTPError as error:
        if missing_ok and error.code == 404:
            return None
        raise
    need(len(data) <= limit)
    return data


def write_input(name, size, digest, data, meta):
    need(len(data) == size and DIGEST(data) == digest)
    output = Path(os.environ["RUNNER_TEMP"]) / "hub-exact-staged-srez"
    output.mkdir(exist_ok=False)
    (output / name).write_bytes(data)
    (output / "proof.json").write_text(json.dumps(meta), encoding="utf-8")


# Exact public release 0.1.27. For every family, asset and sidecar IDs are immutable.
# Non-native receipts are used only to prove that the installed app remains link-only.
PUBLIC_027 = {
    "native": ("Srez-Preview-Setup-0.1.27-x64.exe", 928342170, 16869689,
               "23ea6a6d43a7af2a128aecda111149f4c2a29278e81ed5ce48638156e1e60abe", 928342230),
    "msi": ("Srez-0.1.27-x64.msi", 928342171, 16939008,
            "443b083ca4b6b3ce78c9612c4a86014c0de3aaa2539a3aaf9d034e4750a50745", 928342172),
    "exe": ("SrezSetup-0.1.27-x64.exe", 928342165, 18408960,
            "0d667cf5de80ab820f81f3c839abbbddca3bdf38c5c425ee61ec2cdc9c7a98b7", 928342168),
}
PUBLIC_027_RECEIPTS = {
    "native": ("native.Srez.Preview_is1", 2585088, "b71e979ae0bade2209e001441c93e8f2af6f1ccc78e5c40d52bbab670424c0c0"),
    "ordinary": ("{47EDAE83-21D7-56A9-A9E0-D3BA4173B5F7}", 2614784,
                 "efdc6b49acef96f939abb891ab9256637547014de91043f3da31585273596b5a"),
}


def use_public(name, aid, size, digest, *, tag, release_id, commit, receipt, sidecar=None, allow_missing=False):
    # Credentials are never sent on this path. A mismatched public tag cannot fall back.
    canonical = "https://api.github.com/repos/" + REPO
    raw = public_bytes(canonical + "/releases/tags/" + tag, 1024**2, missing_ok=allow_missing)
    if raw is None:
        return False
    r = json.loads(raw)
    need(r["id"] == release_id and r["tag_name"] == tag and not r["draft"] and not r["prerelease"])
    info = json.loads(public_bytes(canonical, 1024**2))
    git = json.loads(public_bytes(canonical + "/git/ref/tags/" + tag, 1024**2))
    target = git["object"]
    if target["type"] == "tag":
        target = json.loads(public_bytes(canonical + "/git/tags/" + target["sha"], 1024**2))["object"]
    need(info["id"] == RID and info["full_name"] == REPO and target["type"] == "commit" and target["sha"] == commit)
    rows = [a for a in r["assets"] if a["name"] == name]
    need(len(rows) == 1 and rows[0]["state"] == "uploaded" and rows[0]["id"] == aid
         and rows[0]["size"] == size and rows[0]["digest"] == "sha256:" + digest)
    url = "https://github.com/" + REPO + "/releases/download/" + tag + "/" + name
    need(rows[0]["browser_download_url"] == url)
    if sidecar is not None:
        sides = [a for a in r["assets"] if a["name"] == name + ".sha256"]
        need(len(sides) == 1 and sides[0]["state"] == "uploaded" and sides[0]["id"] == sidecar
             and sides[0]["browser_download_url"] == url + ".sha256" and 0 < sides[0]["size"] <= 256)
        side = public_bytes(url + ".sha256", 256)
        need(len(side) == sides[0]["size"] and sides[0]["digest"] == "sha256:" + DIGEST(side)
             and side.decode("utf-8-sig").split() == [digest, name])
    arp, length, sha = receipt
    metadata = dict(asset_name=name, asset_bytes=size, asset_sha256=digest, arp_identity=arp,
                    installed_exe_sha256=sha, installed_exe_bytes=length)
    write_input(name, size, digest, public_bytes(url, size), metadata)
    print(f"Verified published {tag} (release {release_id}, asset {aid}, commit {commit}); {name}")
    return True

def main():
    key = sys.argv[1]
    need(key in SPEC and os.environ.get("GITHUB_REPOSITORY") == "native-rs/hub"
         and (os.environ.get("GITHUB_EVENT_NAME") == "pull_request" or
              (os.environ.get("GITHUB_EVENT_NAME") in ("push", "workflow_dispatch") and os.environ.get("GITHUB_REF") == "refs/heads/main"))
         and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted")
    tag = sys.argv[2] if len(sys.argv) == 3 else TAG
    need(tag in (TAG, "v0.1.27"))
    if tag == "v0.1.27":
        need(not any(os.environ.get(k) for k in ("GITHUB_TOKEN", "GH_TOKEN", "NATIVE_GITHUB_TOKEN")))
        name, aid, size, digest, sidecar = PUBLIC_027[key]
        receipt = PUBLIC_027_RECEIPTS["native" if key == "native" else "ordinary"]
        need(use_public(name, aid, size, digest, tag=tag, release_id=494670903,
                        commit="50abdd398f0761d18a96ef3b45cf6e9aeb74ff73", sidecar=sidecar, receipt=receipt))
        return
    name, aid, size, digest, zid, zh, zn, eid, eh, en = SPEC[key]
    receipt = (("native.Srez.Preview_is1", 2399232, "e3e8e86f8ab92d2bc912bab9380921328b148d1ed3c2e0c5f23ab1f356fc2494")
               if key == "native" else ("{B0A48C05-DBD3-5950-9E6A-580EF44934A3}", 2428928,
                                         "831742ecccc15c9a8a21929efe5e5b509eea7d0c1150d8571e5a05e8443e973a"))
    if use_public(name, aid, size, digest, tag=TAG, release_id=HELD, commit=COMMIT, receipt=receipt, allow_missing=True):
        return
    run = json.loads(api(f"/actions/runs/{RUN}"))
    need(run["repository"]["id"] == RID and run["head_repository"]["full_name"] == REPO
         and run["head_sha"] == COMMIT and run["head_branch"] == "main" and run["event"] == "push"
         and run["conclusion"] == "success")
    held = sole_json(archive(17369344594, "8024cd67a7b559f734ccc8226ca2df694722bfe5ddc480d68814b0be58f7a798",
                             "srez-0.1.26-held-receipt"))
    need(held["schema"] == "srez.held.v1" and held["repository"] == RID and held["commit"] == COMMIT
         and held["source_run"] == RUN and held["draft"]["id"] == HELD and held["draft"]["tag"] == TAG)
    rows = [r for r in held["draft"]["assets"] if r["name"] == name]
    need(rows == [dict(name=name, id=aid, bytes=size, sha256=digest)])
    proof = sole_json(archive(eid, eh, en))
    need(proof["repository_id"] == RID and proof["source_commit"] == COMMIT and proof["component"] == "native.srez"
         and proof["tag"] == TAG and len(proof["packages"]) == 1)
    meta = proof["packages"][0]
    need(meta["asset_name"] == name and meta["asset_bytes"] == size and meta["asset_sha256"] == digest
         and meta["windows_run_id"] == RUN and meta["installed_exe"] == "Srez.exe"
         and meta["family"] == {"native": "native-setup", "exe": "msi-wrapper", "msi": "msi"}[key])
    table = json.loads(Path("assets/runtime-binding.v1.json").read_text(encoding="utf-8"))
    owner = [r for r in table["rows"] if r["component"] == "native.srez" and r["tag"] == TAG]
    need(len(owner) == 1)
    if key == "native":
        p = owner[0]
        need((p["release_id"], p["asset_id"], p["asset_bytes"], p["asset_sha256"], p["arp"], p["exe_bytes"], p["exe_sha256"]) ==
             (HELD, aid, size, digest, meta["arp_identity"], meta["installed_exe_bytes"], meta["installed_exe_sha256"]))
        need(p["commit"] == COMMIT and p["attestation_run"] == RUN and p["attestation_artifact"] == eid and p["attestation_sha256"] == eh)
    else:
        need(meta["arp_identity"] == "{B0A48C05-DBD3-5950-9E6A-580EF44934A3}" and meta["installed_exe_sha256"] != owner[0]["exe_sha256"])
    with archive(zid, zh, zn) as z:
        records = [i for i in z.infolist() if i.filename == name]
        need(len(records) == 1 and records[0].file_size == size)
        data = z.read(records[0])
    write_input(name, size, digest, data, meta)
    print(f"Verified staged release {HELD}, {key} asset {aid}, original source {COMMIT}, installed sha {meta['installed_exe_sha256']}; no public feed claim")


if __name__ == "__main__":
    main()
