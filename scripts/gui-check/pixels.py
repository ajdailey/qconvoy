#!/usr/bin/env python3
"""Screenshot measurements for the gui-check drivers.

    pixels.py diff A.png B.png [X Y W H]   box of the pixels that differ
    pixels.py luma IMG X Y W H              mean relative luminance, 0 to 1
    pixels.py contrast IMG RECTS            WCAG ratio per rectangle (stdin
                                            lines "name<TAB>x y w h")
    pixels.py icon IMG X Y W H LIGHT DARK   which SVG the crop matches
    pixels.py same A.png B.png X Y W H      exit 0 when the crops match
    pixels.py sprite WITH.png BARE.png X Y W H
                                            hash of the pixels that differ
                                            between a shot with the cursor
                                            and one without: the cursor
"""

import sys

from PIL import Image, ImageChops


def rgb(path):
    return Image.open(path).convert("RGB")


def lin(c):
    c = c / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def luminance(p):
    r, g, b = p[:3]
    return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)


def ratio(a, b):
    hi, lo = max(a, b), min(a, b)
    return (hi + 0.05) / (lo + 0.05)


def box(args):
    x, y, w, h = (int(v) for v in args)
    return (x, y, x + w, y + h)


def cmd_diff(a, b, *area):
    diff = ImageChops.difference(rgb(a), rgb(b)).convert("L").point(lambda v: 255 if v > 24 else 0)
    if area:
        crop = box(area)
        diff = diff.crop(crop)
        ox, oy = crop[0], crop[1]
    else:
        ox = oy = 0
    bb = diff.getbbox()
    if bb is None:
        return 1
    print(bb[0] + ox, bb[1] + oy, bb[2] - bb[0], bb[3] - bb[1])
    return 0


def cmd_luma(img, *area):
    crop = rgb(img).crop(box(area))
    px = list(crop.getdata())
    print(f"{sum(luminance(p) for p in px) / len(px):.3f}")
    return 0


def cmd_contrast(img):
    """Background: the commonest color in the rectangle. Text: the pixel
    farthest from it in luminance. Prints name, ratio, colors; exit 1 when
    any ratio is under 4.5."""
    im = rgb(img)
    worst = 99.0
    for line in sys.stdin:
        name, _, rect = line.rstrip("\n").partition("\t")
        crop = im.crop(box(rect.split()))
        colors = crop.getcolors(1 << 20)
        if not colors:
            continue
        bg = max(colors)[1]
        lb = luminance(bg)
        fg = max(colors, key=lambda c: abs(luminance(c[1]) - lb))[1]
        r = ratio(lb, luminance(fg))
        if fg == bg:
            continue
        worst = min(worst, r)
        print(f"{name}\t{r:.2f}\tbg #{bg[0]:02x}{bg[1]:02x}{bg[2]:02x}\tfg #{fg[0]:02x}{fg[1]:02x}{fg[2]:02x}")
    print(f"minimum\t{worst:.2f}")
    return 0 if worst >= 4.5 else 1


def render(svg, size):
    import gi

    gi.require_version("GdkPixbuf", "2.0")
    from gi.repository import GdkPixbuf

    pb = GdkPixbuf.Pixbuf.new_from_file_at_size(svg, size, size)
    mode = "RGBA" if pb.get_has_alpha() else "RGB"
    im = Image.frombuffer(
        mode, (pb.get_width(), pb.get_height()), pb.get_pixels(), "raw", mode, pb.get_rowstride(), 1
    )
    return im.convert("RGBA")


def cmd_icon(img, x, y, w, h, light, dark):
    """Prints light or dark: the SVG whose rendering over the crop's corner
    color differs least from the crop."""
    crop = rgb(img).crop(box((x, y, w, h)))
    bg = crop.getpixel((0, 0))
    scores = {}
    for name, svg in (("light", light), ("dark", dark)):
        icon = render(svg, int(w))
        base = Image.new("RGBA", icon.size, bg + (255,))
        base.alpha_composite(icon)
        d = ImageChops.difference(base.convert("RGB"), crop.resize(icon.size))
        scores[name] = sum(sum(p) for p in d.getdata()) / (icon.size[0] * icon.size[1])
    best = min(scores, key=scores.get)
    print(best, f"light={scores['light']:.1f}", f"dark={scores['dark']:.1f}")
    return 0


def cmd_same(a, b, *area):
    d = ImageChops.difference(rgb(a).crop(box(area)), rgb(b).crop(box(area)))
    return 0 if d.convert("L").point(lambda v: 255 if v > 24 else 0).getbbox() is None else 1


def cmd_sprite(with_cursor, bare, *area):
    a = rgb(with_cursor).crop(box(area))
    b = rgb(bare).crop(box(area))
    out = []
    for i, (p, q) in enumerate(zip(a.getdata(), b.getdata())):
        if p != q:
            out.append((i, p))
    print(f"{len(out)}:{hash(tuple(out)) & 0xFFFFFFFF:08x}")
    return 0


def main():
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    return globals()["cmd_" + sys.argv[1]](*sys.argv[2:])


if __name__ == "__main__":
    sys.exit(main())
