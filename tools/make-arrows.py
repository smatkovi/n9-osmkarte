#!/usr/bin/env python3
"""Draws the turn pictures of the driving view (meego/qml/pfeile/*.png).

Own drawings. The numbers match those of Nokia Drive, whose pictures the
app uses instead when Drive is installed on the phone.   needs: rsvg-convert
"""
import math, os, subprocess
OUT = os.path.join(os.path.dirname(__file__), "..", "meego", "qml", "pfeile")
W, G = "#f5f5f5", "#f5f5f5"

def head(x, y, deg, size=23):
    """triangle with its tip in direction deg (0 up, clockwise), base at x, y"""
    a = math.radians(deg); ux, uy = math.sin(a), -math.cos(a); rx, ry = -uy, ux
    pts = [(x + rx * size, y + ry * size), (x + ux * size * 1.25, y + uy * size * 1.25), (x - rx * size, y - ry * size)]
    return '<path d="M%s Z" fill="%s"/>' % (" L".join("%.1f %.1f" % p for p in pts), W)

def line(pts, w=17, col=W, extra=""):
    return '<path d="M%s" fill="none" stroke="%s" stroke-width="%d" stroke-linejoin="round" %s/>' % (
        " L".join("%.1f %.1f" % p for p in pts), col, w, extra)

def turn(deg):
    """from below to the middle, then off at the angle"""
    a = math.radians(deg); s = 1 if deg >= 0 else -1
    bx, by, l = 48 - s * 15 * abs(math.sin(a)), (52 if abs(deg) < 100 else 30), 30
    ex, ey = bx + l * math.sin(a), by - l * math.cos(a)
    return line([(bx, 94), (bx, by), (ex, ey)]) + head(ex, ey, deg)

def keep(s):
    return line([(48 - 12 * s, 94), (48 - 12 * s, 66), (48 + 8 * s, 44), (48 + 8 * s, 32)]) + head(48 + 8 * s, 32, 0)

def uturn(s):
    return ('<path d="M%d 94 V38 a20 20 0 0 %d %d 0 V54" fill="none" stroke="%s" stroke-width="17"/>'
            % (48 - 20 * s, 1 if s > 0 else 0, 40 * s, W)) + head(48 + 20 * s, 54, 180)

def roundabout(n):
    # exit n of an imagined ring, counter-clockwise from the entry below
    total = max(4, n + 1) if n > 3 else 4
    deg = 180 - 360.0 * n / total
    cx, cy, r = 48, 46, 21
    out = '<circle cx="%d" cy="%d" r="%d" fill="none" stroke="%s" stroke-width="12" opacity="0.45"/>' % (cx, cy, r, G)
    a = math.radians(deg)
    ex, ey = cx + r * math.sin(a), cy - r * math.cos(a)
    big = 1 if 360.0 * n / total > 180 else 0
    out += '<path d="M%d 94 V%d A%d %d 0 %d 0 %.2f %.2f" fill="none" stroke="%s" stroke-width="12"/>' % (cx, cy + r, r, r, big, ex, ey, W)
    hx, hy = cx + (r + 5) * math.sin(a), cy - (r + 5) * math.cos(a)
    out += head(hx, hy, deg, 14)
    out += '<text x="%d" y="%d" font-family="sans-serif" font-weight="bold" font-size="%d" text-anchor="middle" fill="%s">%d</text>' % (
        cx, cy + 9, 26 if n < 10 else 21, W, n)
    return out

def flag():
    out = '<path d="M14 8 V90" stroke="%s" stroke-width="7"/><rect x="18" y="10" width="64" height="48" fill="%s"/>' % (W, W)
    for i in range(4):
        for j in range(3):
            if (i + j) % 2: out += '<rect x="%d" y="%d" width="16" height="16" fill="#222"/>' % (18 + 16 * i, 10 + 16 * j)
    return out

def ferry():
    return ('<path d="M18 52 H78 L68 72 H28 Z M34 34 H62 V48 H34 Z M44 20 H52 V32 H44 Z" fill="%s"/>'
            '<path d="M8 82 q10 -9 20 0 t20 0 t20 0 t20 0" fill="none" stroke="%s" stroke-width="6"/>') % (W, W)

pics = {1: line([(48, 94), (48, 34)]) + head(48, 34, 0), 2: uturn(1), 3: uturn(-1),
        4: keep(1), 5: turn(45), 6: turn(90), 7: turn(135),
        8: keep(-1), 9: turn(-45), 10: turn(-90), 11: turn(-135), 43: flag(), 44: ferry()}
for n in range(1, 13): pics[17 + n] = roundabout(n)
os.makedirs(OUT, exist_ok=True)

def save(name, body, size=96):
    svg = '<svg xmlns="http://www.w3.org/2000/svg" width="%d" height="%d" viewBox="0 0 96 96">%s</svg>' % (size, size, body)
    subprocess.run(["rsvg-convert", "-o", os.path.join(OUT, name + ".png")], input=svg.encode(), check=True)

for k, body in pics.items(): save(str(k), body)
save("position", '<circle cx="48" cy="48" r="44" fill="#ffffff" opacity="0.35"/>'
     '<path d="M48 8 L78 80 L48 64 L18 80 Z" fill="#1a73e8" stroke="#ffffff" stroke-width="6" stroke-linejoin="round"/>', 88)
