"""Draws Zeta's icon: the island with a drop hanging from it.

    python tools/icon.py            writes apps/zeta/assets/*.ico and zeta.svg
    python tools/icon.py --preview  also writes target/icon-preview.png

Needs Pillow. The .ico files are committed, so the build does not run this.
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "apps" / "zeta" / "assets"

ORANGE = "#ff4a1c"
INK = "#0b0b0c"
PAPER = "#f1efe9"

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
SS = 8

PILL = (12.0, 13.0, 52.0, 28.0)
DROP = (32.0, 43.5, 8.0)
NECK_Y = 33.5
DOT = (45.0, 20.5, 2.4)


def drop_curves(neck):
    """The neck and drop as cubic curves, starting on the pill's lower edge."""
    cx, cy, r = DROP
    base = PILL[3] - 1.0
    k = r * 0.5523
    left, right = cx - neck, cx + neck
    return (cx - 12.5, base), [
        ((cx - 6.0, base), (left, base + 1.5), (left, NECK_Y)),
        ((left, NECK_Y + 3.0), (cx - r, cy - 5.0), (cx - r, cy)),
        ((cx - r, cy + k), (cx - k, cy + r), (cx, cy + r)),
        ((cx + k, cy + r), (cx + r, cy + k), (cx + r, cy)),
        ((cx + r, cy - 5.0), (right, NECK_Y + 3.0), (right, NECK_Y)),
        ((right, base + 1.5), (cx + 6.0, base), (cx + 12.5, base)),
    ]


def flatten(start, curves, steps=40):
    pts = [start]
    for c1, c2, end in curves:
        p0 = pts[-1]
        for i in range(1, steps + 1):
            t = i / steps
            u = 1 - t
            pts.append(tuple(
                u * u * u * p0[a] + 3 * u * u * t * c1[a] + 3 * u * t * t * c2[a] + t * t * t * end[a]
                for a in (0, 1)
            ))
    return pts


def neck_for(px):
    return 3.3 if px <= 24 else 2.6


def dot_for(px):
    return 3.2 if px <= 24 else DOT[2]


def draw_mark(d, to, fill, neck, dot_fill=None, dot_r=DOT[2]):
    x0, y0, x1, y1 = PILL
    (ax, ay), (bx, by) = to(x0, y0), to(x1, y1)
    d.rounded_rectangle((ax, ay, bx, by), radius=(by - ay) / 2, fill=fill)
    start, curves = drop_curves(neck)
    d.polygon([to(x, y) for x, y in flatten(start, curves)], fill=fill)
    if dot_fill:
        (cx, cy), (ex, _) = to(DOT[0], DOT[1]), to(DOT[0] + dot_r, DOT[1])
        r = ex - cx
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=dot_fill)


def app_icon(px):
    n = px * SS
    s = n / 64
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, n - 1, n - 1), radius=15 * s, fill=ORANGE)
    draw_mark(d, lambda x, y: (x * s, y * s), INK, neck_for(px), PAPER, dot_for(px))
    return img.resize((px, px), Image.LANCZOS)


def tray_icon(px, fill):
    n = px * SS
    s = n / 64 * 1.5
    mid = (PILL[1] + DROP[1] + DROP[2]) / 2
    img = Image.new("RGBA", (n, n), (0, 0, 0, 0))
    to = lambda x, y: ((x - 32) * s + n / 2, (y - mid) * s + n / 2)
    draw_mark(ImageDraw.Draw(img), to, fill, 3.0 if px <= 24 else 2.6)
    return img.resize((px, px), Image.LANCZOS)


def save_ico(path, make):
    frames = [make(px) for px in SIZES]
    frames[-1].save(path, format="ICO", sizes=[(px, px) for px in SIZES], append_images=frames[:-1])


def svg():
    start, curves = drop_curves(neck_for(64))
    f = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
    path = f"M{f(start[0])} {f(start[1])}" + "".join(
        "C" + " ".join(f"{f(x)} {f(y)}" for x, y in c) for c in curves
    ) + "z"
    x0, y0, x1, y1 = PILL
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
        f'<rect width="64" height="64" rx="15" fill="{ORANGE}"/>'
        f'<rect x="{f(x0)}" y="{f(y0)}" width="{f(x1 - x0)}" height="{f(y1 - y0)}" rx="{f((y1 - y0) / 2)}" fill="{INK}"/>'
        f'<path d="{path}" fill="{INK}"/>'
        f'<circle cx="{f(DOT[0])}" cy="{f(DOT[1])}" r="{f(DOT[2])}" fill="{PAPER}"/>'
        "</svg>\n"
    )


def preview(path):
    sheet = Image.new("RGBA", (900, 420), "#1b1e25")
    ImageDraw.Draw(sheet).rectangle((450, 0, 900, 420), fill="#e6ebf2")
    for half, tray in ((0, "#ffffff"), (450, INK)):
        sheet.alpha_composite(app_icon(256), (half + 20, 20))
        x = half + 290
        for px in (64, 48, 32, 24, 16):
            sheet.alpha_composite(app_icon(px), (x, 20))
            sheet.alpha_composite(tray_icon(px, tray), (x, 110))
            x += px + 12
        big = app_icon(16).resize((128, 128), Image.NEAREST)
        sheet.alpha_composite(big, (half + 20, 285))
        sheet.alpha_composite(tray_icon(16, tray).resize((128, 128), Image.NEAREST), (half + 160, 285))
        sheet.alpha_composite(tray_icon(256, tray).resize((128, 128), Image.LANCZOS), (half + 300, 285))
    path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(path)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    save_ico(OUT / "zeta.ico", app_icon)
    save_ico(OUT / "tray-light.ico", lambda px: tray_icon(px, "#ffffff"))
    save_ico(OUT / "tray-dark.ico", lambda px: tray_icon(px, INK))
    (OUT / "zeta.svg").write_text(svg(), encoding="utf-8")
    if "--preview" in sys.argv:
        preview(ROOT / "target" / "icon-preview.png")


if __name__ == "__main__":
    main()
