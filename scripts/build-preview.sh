#!/usr/bin/env bash
# Place the exact nine installers listed in packages.json in dist/packages/ first.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --release --locked verify_bundle -- --ignored
(cd assets && x86_64-w64-mingw32-windres mark.rc -o mark-res.o)
target=x86_64-pc-windows-gnu
out=target/$target/release
cargo build --target "$target" --release --locked --bin Hub --target-dir target
makensis -V2 setup-preview.nsi
(cd dist && sha256sum Hub-Preview-Setup-0.6.0-x64.exe > SHA256.txt)
