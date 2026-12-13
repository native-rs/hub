#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
(cd assets && x86_64-w64-mingw32-windres mark.rc -o mark-res.o)
target=x86_64-pc-windows-gnu
out=target/$target/release
cargo build --target "$target" --release --locked --bin Hub --target-dir target
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p dist
makensis -V2 -INPUTCHARSET UTF8 "-DPREVIEW_VERSION=$version" setup-preview.nsi
(cd dist && sha256sum "Hub-Preview-Setup-$version-x64.exe" > SHA256.txt)
