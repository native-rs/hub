"""Verify actual Windows and visual dependency origins, not dormant vendor metadata."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SDK = "https://github.com/native-rs/sdk"
BRIDGE = "https://github.com/native-rs/bridge"
PINS = {"native-ui": (SDK, "67d01a2783b73f288c7a04e0262c3ce936ded147"), "native-contracts": (SDK, "67d01a2783b73f288c7a04e0262c3ce936ded147"), "native-bridge": (BRIDGE, "80cc2c43728a94cc52830760ac437de21b75ff17")}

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
    approved = json.loads((ROOT / "assets/runtime-binding.v1.json").read_text(encoding="utf-8"))
    if (approved["bridge_rev"], approved["sdk_rev"]) != (
        PINS["native-bridge"][1], PINS["native-contracts"][1]
    ):
        raise SystemExit("Reviewed providers must use the exact protocol pins in the application")
    check(ROOT / "Cargo.toml", PINS)
    check(ROOT / "visual-tests/Cargo.toml", ["native-ui"])
