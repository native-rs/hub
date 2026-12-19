"""Verify actual Windows and visual dependency origins, not dormant vendor metadata."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SDK = "https://github.com/native-rs/sdk"
BRIDGE = "https://github.com/native-rs/bridge"
PINS = {"native-ui": (SDK, "b98e608cc06ad92c888ac6b5061210b1394c4b61"), "native-contracts": (SDK, "3c71f9487a1e1faae5a0d95e26dc4301225f1580"), "native-bridge": (BRIDGE, "bf3383b65124828ca213c6b1b1e4d79484c463a4")}

def check(manifest, expected):
    data = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path", str(manifest)], cwd=ROOT))
    root_id = data["resolve"]["root"]
    nodes = {p["id"]: p for p in data["resolve"]["nodes"]}
    active = set()
    stack = [root_id]
    while stack:
        ident = stack.pop()
        if ident not in active:
            active.add(ident)
            stack.extend(link["pkg"] for link in nodes[ident]["deps"] if any(k["kind"] in (None,"build") for k in link["dep_kinds"]))
    pkgs = [p for p in data["packages"] if p["id"] in active]
    for name in expected:
        url, rev = PINS[name]
        got = [p["source"] for p in pkgs if p["name"] == name]
        want = f"git+{url}?rev={rev}#{rev}"
        if got != [want]:
            raise SystemExit(f"{manifest}: expected one {name} from {want}, saw {got}")
    print(f"{manifest.name}: verified {', '.join(expected)}")

if __name__ == "__main__":
    check(ROOT / "Cargo.toml", PINS)
    check(ROOT / "visual-tests/Cargo.toml", ["native-ui"])
