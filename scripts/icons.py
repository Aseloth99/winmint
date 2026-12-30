"""Draws the app's icon in every size: a mint leaf on a mint tile.

    py -3 scripts/icons.py

The leaf is where two circles meet, turned to the upper right, with a vein that runs on as its stem. The small ones have
a wider vein, so that it is still seen in the tray.
"""
from math import cos, radians, sin
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ICONS = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
TOP, BOTTOM = (94, 234, 176), (16, 158, 112)
LEAF, VEIN = (255, 255, 255), (20, 140, 102)
SS = 16  # drawn this much larger, then averaged
# size: width of the vein, side veins
GRID = {16: (1.7, 0), 20: (2.0, 0), 24: (2.2, 0), 32: (2.6, 1), 40: (3.0, 1), 48: (3.2, 2), 64: (3.8, 2), 128: (7.0, 2), 256: (13.0, 2)}


def tile(size: int) -> Image.Image:
    big = size * SS
    line = Image.linear_gradient("L").resize((big * 2, big * 2)).rotate(45, resample=Image.BICUBIC)
    line = line.crop((big // 2, big // 2, big // 2 + big, big // 2 + big))
    low, high = line.getextrema()
    line = line.point(lambda v: round((v - low) * 255 / (high - low)))
    shade = Image.composite(Image.new("RGB", (big, big), BOTTOM), Image.new("RGB", (big, big), TOP), line)
    mask = Image.new("L", (big, big), 0)
    inset = 0 if size <= 64 else round(big * 0.04)
    ImageDraw.Draw(mask).rounded_rectangle((inset, inset, big - 1 - inset, big - 1 - inset), radius=round(big * 0.24), fill=255)
    shade.putalpha(mask)
    return shade


def draw(size: int) -> Image.Image:
    vein, sides = GRID[size]
    picture = tile(size)
    big = size * SS
    # two circles whose middles lie across the leaf's axis
    middle, length = big * 0.53, big * (0.74 if size > 24 else 0.8)
    radius = length * 0.61
    off = (radius**2 - (length / 2) ** 2) ** 0.5
    axis = radians(-45)
    ax, ay = cos(axis), sin(axis)
    cx, cy = middle + big * 0.01, big - middle - big * 0.01

    def circle(side: int) -> Image.Image:
        m = Image.new("L", (big, big), 0)
        x, y = cx - ay * off * side, cy + ax * off * side
        ImageDraw.Draw(m).ellipse((x - radius, y - radius, x + radius, y + radius), fill=255)
        return m

    leaf = ImageChops.multiply(circle(1), circle(-1))
    d = ImageDraw.Draw(picture)

    def line(x0: float, y0: float, x1: float, y1: float, width: float, colour) -> None:
        d.line((x0, y0, x1, y1), fill=colour, width=round(width))
        r = width / 2
        for x, y in ((x0, y0), (x1, y1)):
            d.ellipse((x - r, y - r, x + r, y + r), fill=colour)

    at = lambda along, across=0.0: (cx + ax * along * length - ay * across * length, cy + ay * along * length + ax * across * length)  # noqa: E731
    # the stem outside the leaf is white, inside it is the vein
    line(*at(-0.44), *at(-0.60), vein * SS, LEAF)
    picture.paste(Image.new("RGB", (big, big), LEAF), (0, 0), leaf)
    line(*at(-0.46), *at(0.20), vein * SS * 0.92, VEIN)
    for n in range(sides):
        start = -0.20 + 0.20 * n
        for side in (-1, 1):
            line(*at(start), *at(start + 0.13, side * (0.17 - 0.02 * n)), vein * SS * 0.7, VEIN)
    return picture.resize((size, size), Image.BOX)


def main() -> None:
    ICONS.mkdir(parents=True, exist_ok=True)
    drawn = {size: draw(size) for size in GRID}
    for size in (16, 20, 24, 32, 40, 48):
        drawn[size].save(ICONS / f"tray_{size}.png")
    drawn[32].save(ICONS / "32x32.png")
    drawn[128].save(ICONS / "128x128.png")
    # (the installer on a backup disc has no reader for pictures)
    (ICONS.parent.parent / "crates/wm-setup/src/simge_128.rgba").write_bytes(drawn[128].convert("RGBA").tobytes())
    drawn[256].save(ICONS / "128x128@2x.png")
    order = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    drawn[256].save(ICONS / "icon.ico", format="ICO", sizes=[(s, s) for s in order], append_images=[drawn[s] for s in order[1:]])


if __name__ == "__main__":
    main()
