#!/usr/bin/env bash
# Builds all Linux packages into dist/: .deb, .rpm, .AppImage and a plain .tar.gz.
# Used by the CI and Release workflows; works locally too:
#   cargo install --locked cargo-deb cargo-generate-rpm
#   scripts/package-linux.sh            # AppImage needs appimagetool (or $APPIMAGETOOL)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
export VERSION

cargo build --release --locked -p patchbay
mkdir -p dist
cargo deb -p patchbay --no-build -o dist/
cargo generate-rpm -p crates/patchbay-app -o dist/
scripts/package-appimage.sh

STAGE="target/tarball/patchbay-$VERSION"
rm -rf "$(dirname "$STAGE")" && mkdir -p "$STAGE"
cp target/release/patchbay LICENSE README.md "$STAGE/"
tar -C "$(dirname "$STAGE")" -czf "dist/Patchbay-$VERSION-linux-x86_64.tar.gz" "patchbay-$VERSION"

ls -l dist/
