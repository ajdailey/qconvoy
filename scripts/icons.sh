#!/usr/bin/env bash
# Renders the committed Windows and macOS icons in packaging/icons from the
# app SVGs in assets/icons/app: <name>.ico (16 to 256 px) and <name>.icns (16
# to 1024 px) for qconvoy (Send and the CLI) and qconvoy-receive. Needs
# ImageMagick 6 (convert) and Python 3 with Pillow; the build reads the
# committed files and needs neither.
set -euo pipefail
cd "$(dirname "$0")/.."
icons=assets/icons/app
out=packaging/icons
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

render() {
    # -strip and the excluded chunks keep dates and tool names out of the PNG.
    convert -background none -density 384 "$1" -resize "$2x$2" -strip \
        -define png:exclude-chunks=date,time,tEXt,zTXt,iTXt "PNG32:$3"
}

for name in qconvoy qconvoy-receive; do
    pngs=()
    for size in 16 24 32 48 64 128 256; do
        render "$icons/$name.svg" "$size" "$work/$name-$size.png"
        pngs+=("$work/$name-$size.png")
    done
    convert "${pngs[@]}" "$out/$name.ico"
    render "$icons/$name.svg" 1024 "$work/$name-1024.png"
    python3 -I - "$work/$name-1024.png" "$out/$name.icns" <<'PY'
import sys
from PIL import Image
Image.open(sys.argv[1]).save(sys.argv[2], format="ICNS")
PY
done
