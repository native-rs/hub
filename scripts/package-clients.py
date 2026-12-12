"""Build the four standalone preview setups and pin all six local packages.

Inputs are locked Windows x64 release builds (Clip and Srez with
--features hub-preview), the official Srez 0.1.14 CAB contents, WebView2
loader and prebuilt Path / Flow setups. Run from a trusted build directory.
"""
import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "dist/packages"
CLIENTS = {
    "Clip": ("rust-clipboard.exe", "Buffer.exe", "assets/buffer.ico", "История буфера обмена."),
    "Run": ("Run.exe", "Run.exe", "assets/mark.ico", "Поиск приложений и команд."),
    "Srez": ("srez.exe", "Srez.exe", "srez/assets/srez.ico", "Снимки и запись экрана."),
    "Pack": ("pack-desktop.exe", "Pack.exe", "installer/art/pack.ico", "Создание и распаковка архивов."),
}
VIDEO = {
    "VideoExe": ("ffmpeg.exe", "b69645257c13ea9d4c8d90fb3066f5d43c2852398795512d425ca58677cc17a0"),
    "SourcesZip": ("FFmpeg-sources.zip", "10a47bc175e76bd4e5a51b0ad9cd2cdd26a5f2067be873ed7f454373f809b02d"),
    "AppReadme": ("Readme.txt", "4fb2cc68870f9118e09b4c971b170d9ef7d6eae6e7fbbc899b9b6e110ee2e1c6"),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build(args, name, version, src):
    source, exe, icon, summary = CLIENTS[name]
    shutil.copyfile(args.bin / source, src / exe)
    shutil.copyfile(args.icons / name.lower() / icon, src / "app.ico")
    flags = []
    if name in ("Run", "Clip"):
        flags.append("-DWEB")
        shutil.copyfile(args.loader, src / "WebView2Loader.dll")
    if name == "Srez":
        flags.append("-DVIDEO")
        for file, (dest, expected) in VIDEO.items():
            if digest(args.cab / file) != expected:
                raise ValueError(f"Unexpected Srez media payload {file}")
            shutil.copyfile(args.cab / file, src / dest)
    subprocess.run(["makensis", "-V2", *flags, f"-DAPP={name}", f"-DVER={version}",
                    f"-DEXE={exe}", f"-DSRC={src}", f"-DSUMMARY={summary}",
                    str(ROOT / "scripts/client-preview.nsi")], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("bin", "icons", "loader", "cab"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    file = ROOT / "packages.json"
    manifest = json.loads(file.read_text())
    OUT.mkdir(exist_ok=True, parents=True)
    for app, record in manifest.items():
        name = app.removeprefix("native.").capitalize()
        if name in CLIENTS:
            with tempfile.TemporaryDirectory() as tmp:
                build(args, name, record["version"], Path(tmp))
        setup = OUT / record["file"]
        if not setup.is_file() or setup.name != f"{name}-Preview-Setup-{record['version']}-x64.exe":
            raise ValueError(f"Missing or mismatched setup {setup}")
        record.update(size=setup.stat().st_size, sha256=digest(setup))
    file.write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
