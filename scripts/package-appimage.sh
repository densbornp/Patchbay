#!/usr/bin/env bash
# Builds dist/Patchbay-<version>-x86_64.AppImage from target/release/patchbay.
# Needs appimagetool (https://github.com/AppImage/appimagetool) in PATH or $APPIMAGETOOL.
#   cargo build --release -p patchbay && scripts/package-appimage.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
APP=com.burningstack.Patchbay
VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
ARCH="${ARCH:-x86_64}"
BIN="${BIN:-target/release/patchbay}"
APPDIR="target/appimage/Patchbay.AppDir"

rm -rf "$APPDIR" && mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/icons/hicolor/scalable/apps"
install -m755 "$BIN" "$APPDIR/usr/bin/patchbay"
install -m644 "packaging/linux/$APP.desktop" "$APPDIR/usr/share/applications/"
install -m644 "packaging/linux/$APP.metainfo.xml" "$APPDIR/usr/share/metainfo/"
install -m644 assets/icons/patchbay.svg "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP.svg"
for s in 16 32 48 64 128 256 512; do
  mkdir -p "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps"
  install -m644 "assets/icons/png/$s.png" "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps/$APP.png"
done
# appimagetool wants the desktop file and icon at the top level, and an AppRun entry point.
cp "packaging/linux/$APP.desktop" "$APPDIR/"
cp assets/icons/png/256.png "$APPDIR/$APP.png"
ln -s "$APP.png" "$APPDIR/.DirIcon"
ln -s usr/bin/patchbay "$APPDIR/AppRun"

mkdir -p dist
OUT="dist/Patchbay-$VERSION-$ARCH.AppImage"
TOOL="${APPIMAGETOOL:-appimagetool}"
if ! command -v "$TOOL" >/dev/null; then
  echo "AppDir ready at $APPDIR; appimagetool not found, skipping the AppImage" >&2
  # In CI a missing AppImage is an error, locally it is fine to skip.
  [[ -n "${CI:-}" ]] && exit 1
  exit 0
fi
ARCH="$ARCH" "$TOOL" --no-appstream "$APPDIR" "$OUT"
echo "$OUT"
