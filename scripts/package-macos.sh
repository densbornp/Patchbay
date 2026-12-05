#!/usr/bin/env bash
# Builds dist/Patchbay-<version>-macos-universal.dmg (Intel + Apple Silicon) on macOS.
#   rustup target add x86_64-apple-darwin aarch64-apple-darwin
#   scripts/package-macos.sh
# The app is ad-hoc signed only. Set MACOS_SIGN_IDENTITY to a "Developer ID Application"
# identity in the keychain to sign it properly (notarization is not done here).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"

for t in x86_64-apple-darwin aarch64-apple-darwin; do
  cargo build --release --locked -p patchbay --target "$t"
done

STAGE="target/macos/dmg"
APPDIR="$STAGE/Patchbay.app"
rm -rf "$STAGE" && mkdir -p "$APPDIR/Contents/MacOS" "$APPDIR/Contents/Resources"
lipo -create -output "$APPDIR/Contents/MacOS/patchbay" \
  target/x86_64-apple-darwin/release/patchbay target/aarch64-apple-darwin/release/patchbay
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APPDIR/Contents/Info.plist"
cp assets/icons/patchbay.icns "$APPDIR/Contents/Resources/patchbay.icns"
plutil -lint "$APPDIR/Contents/Info.plist"

if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
  codesign --force --deep --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$APPDIR"
else
  codesign --force --deep --sign - "$APPDIR"   # ad-hoc: required to run on Apple Silicon
fi
codesign --verify --deep --strict "$APPDIR"
lipo -info "$APPDIR/Contents/MacOS/patchbay"

ln -s /Applications "$STAGE/Applications"
mkdir -p dist
OUT="dist/Patchbay-$VERSION-macos-universal.dmg"
rm -f "$OUT"
hdiutil create -volname Patchbay -srcfolder "$STAGE" -ov -format UDZO "$OUT"
echo "$OUT"
