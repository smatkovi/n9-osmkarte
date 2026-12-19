#!/usr/bin/env python3
"""Draws the launcher icon: a little map with a route and a red pin.

    python3 icons/make-icon.py      # -> icons/icon-80.png, icons/icon-64.png

The outline is the superellipse the N9 stock icons share (n = 2.75, 78 px
on the 80 px canvas), computed here, not copied from Nokia's theme.
"""
from PIL import Image, ImageDraw, ImageFilter

HERE = __file__.rsplit("/", 1)[0] if "/" in __file__ else "."
S = 4
N = 80 * S


def squircle_mask(size, width, n=2.75):
    m = Image.new("L", (size, size), 0)
    px = m.load()
    c = (size - 1) / 2.0
    a = width / 2.0
    for y in range(size):
        for x in range(size):
            if (abs(x - c) / a) ** n + (abs(y - c) / a) ** n <= 1.0:
                px[x, y] = 255
    return m


def main():
    bild = Image.new("RGBA", (N, N), (236, 232, 222, 255))
    d = ImageDraw.Draw(bild)
    # a little map: green park, blue river, white streets
    d.polygon([(0, 52 * S), (30 * S, 40 * S), (80 * S, 58 * S), (80 * S, 80 * S), (0, 80 * S)], fill=(200, 226, 180, 255))
    d.line([(0, 22 * S), (28 * S, 30 * S), (52 * S, 18 * S), (80 * S, 26 * S)], fill=(150, 196, 236, 255), width=7 * S)
    for (a, b) in [((8, 0), (20, 80)), ((0, 64), (80, 46)), ((50, 0), (62, 80))]:
        d.line([(a[0] * S, a[1] * S), (b[0] * S, b[1] * S)], fill=(255, 255, 255, 255), width=5 * S)
    # route in blue
    d.line([(14 * S, 70 * S), (28 * S, 56 * S), (44 * S, 52 * S), (54 * S, 34 * S)], fill=(26, 115, 232, 255), width=4 * S)
    # red pin
    cx, cy = 54 * S, 30 * S
    d.polygon([(cx - 9 * S, cy - 4 * S), (cx + 9 * S, cy - 4 * S), (cx, cy + 14 * S)], fill=(232, 65, 47, 255))
    d.ellipse([cx - 11 * S, cy - 22 * S, cx + 11 * S, cy], fill=(232, 65, 47, 255))
    d.ellipse([cx - 4 * S, cy - 15 * S, cx + 4 * S, cy - 7 * S], fill=(255, 255, 255, 255))
    maske = squircle_mask(N, 78 * S)
    out = Image.new("RGBA", (N, N), (0, 0, 0, 0))
    out.paste(bild, (0, 0), maske)
    out.resize((80, 80), Image.LANCZOS).save(HERE + "/icon-80.png")
    out.resize((64, 64), Image.LANCZOS).save(HERE + "/icon-64.png")


if __name__ == "__main__":
    main()
