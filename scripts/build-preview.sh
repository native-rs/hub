#!/usr/bin/env bash
# Place the exact nine installers listed in packages.json in dist/packages/ first.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --release --locked verify_bundle -- --ignored
(cd assets && x86_64-w64-mingw32-windres mark.rc -o mark-res.o)
target=x86_64-pc-windows-gnu
out=target/$target/release
cargo build --target "$target" --release --locked --bin Hub --target-dir target
loader=$(cargo metadata --format-version 1 --locked --filter-platform "$target" | python3 -c '
import json,sys,pathlib
manifest,=[p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"]=="webview2-com-sys"]
print(pathlib.Path(manifest).parent/"x64"/"WebView2Loader.dll")')
cp "$loader" "$out/WebView2Loader.dll"
makensis -V2 setup-preview.nsi
(cd dist && sha256sum Hub-Preview-Setup-0.5.1-x64.exe > SHA256.txt)
