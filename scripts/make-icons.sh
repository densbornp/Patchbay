#!/usr/bin/env bash
# Renders assets/icons/patchbay.svg into the PNG sizes, .ico (Windows) and .icns (macOS)
# that are committed next to it. Needs ImageMagick with librsvg and python3.
set -euo pipefail
cd "$(dirname "$0")/../assets/icons"

mkdir -p png
for s in 16 24 32 48 64 128 256 512 1024; do
  magick -background none -density 384 patchbay.svg -resize "${s}x${s}" -strip -depth 8 \
    -define png:compression-level=9 "png/${s}.png"
done

magick png/16.png png/24.png png/32.png png/48.png png/64.png png/128.png png/256.png patchbay.ico

# .icns = "icns" + total length + (type, length, PNG data) chunks; macOS reads PNG chunks.
python3 - <<'PY'
import struct
chunks = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256),
          ("ic09", 512), ("ic10", 1024), ("ic11", 32), ("ic12", 64), ("ic13", 256), ("ic14", 512)]
body = b""
for kind, size in chunks:
    data = open(f"png/{size}.png", "rb").read()
    body += kind.encode() + struct.pack(">I", len(data) + 8) + data
open("patchbay.icns", "wb").write(b"icns" + struct.pack(">I", len(body) + 8) + body)
PY
echo "icons written to $(pwd)"
