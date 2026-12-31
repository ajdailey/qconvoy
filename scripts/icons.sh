#!/usr/bin/env bash
# Renders the committed Windows and macOS icons in packaging/icons from the
# app SVGs in assets/icons/app: <name>.ico (16 to 256 px) and <name>.icns (16
# to 1024 px) for qconvoy (Send and the CLI) and qconvoy-receive. Needs
# ImageMagick 6 (convert) and Python 3 with Pillow; the build reads the
# committed files and needs neither. convert uses inkscape when the host has
# it, else ImageMagick's own SVG renderer, which can drop a stroke without an
# error; the script fails when the ring or its tail is not drawn.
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
    render "$icons/$name.svg" 1024 "$work/$name-1024.png"
    python3 -I - "$icons/$name.svg" "$work/$name-1024.png" "$out/$name.icns" <<'PY'
import re
import sys
from PIL import Image
svg, png, icns = sys.argv[1:]
with open(svg, encoding="utf-8") as f:
    color = re.findall(r'<circle [^>]*stroke="(#[0-9A-F]{6})"', f.read())[-1]
image = Image.open(png).convert("RGBA")
# The middle of the ring's stroke at its left edge, and of the tail.
for part, at in (("ring", (212, 472)), ("tail", (738, 730))):
    drawn = "#%02X%02X%02X" % image.getpixel(at)[:3]
    if drawn != color:
        sys.exit(f"icons: {svg}: the {part} is {drawn}, not {color}; convert's SVG renderer did not draw it")
image.save(icns, format="ICNS")
PY
    pngs=()
    for size in 16 24 32 48 64 128 256; do
        render "$icons/$name.svg" "$size" "$work/$name-$size.png"
        pngs+=("$work/$name-$size.png")
    done
    convert "${pngs[@]}" "$out/$name.ico"
done
