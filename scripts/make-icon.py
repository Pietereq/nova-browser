# Draws NOVA's app icon (D-029): a four-pointed star bursting out of a dark rounded square, in the Hα accent.
# Run: python scripts/make-icon.py  ->  src-tauri/icons/icon.ico (16-256 px), icon.png (512), public/logo.png (128).
# Needs Pillow. Drawn at 4x and downscaled per size, so small sizes stay crisp.
import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
BG_TOP, BG_BOTTOM = (34, 26, 52), (13, 15, 26)
STAR_IN, STAR_OUT = (255, 236, 214), (255, 107, 129)
GLOW = (255, 107, 129)


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def star(size, cx, cy, r_long, r_short, points=4, rot=-math.pi / 2):
    pts = []
    for i in range(points * 2):
        ang = rot + i * math.pi / points
        r = r_long if i % 2 == 0 else r_short
        pts.append(((cx + r * math.cos(ang)) * size, (cy + r * math.sin(ang)) * size))
    return pts


def render(px):
    s = px * 4
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    # Rounded square with a vertical gradient.
    grad = Image.new("RGBA", (s, s))
    gd = ImageDraw.Draw(grad)
    for y in range(s):
        gd.line([(0, y), (s, y)], fill=lerp(BG_TOP, BG_BOTTOM, y / s) + (255,))
    mask = Image.new("L", (s, s), 0)
    margin = round(s * 0.06)
    ImageDraw.Draw(mask).rounded_rectangle([margin, margin, s - margin, s - margin], radius=round(s * 0.23), fill=255)
    img.paste(grad, (0, 0), mask)

    # Soft accent glow behind the star.
    glow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([s * 0.22, s * 0.22, s * 0.78, s * 0.78], fill=GLOW + (150,))
    glow = glow.filter(ImageFilter.GaussianBlur(s * 0.09))
    img.alpha_composite(Image.composite(glow, Image.new("RGBA", (s, s)), mask))

    # Orbit ring (skipped at tiny sizes where it would only blur).
    if px >= 32:
        ring = Image.new("RGBA", (s, s), (0, 0, 0, 0))
        w = max(2, round(s * 0.022))
        ImageDraw.Draw(ring).ellipse([s * 0.2, s * 0.2, s * 0.8, s * 0.8], outline=(255, 160, 170, 110), width=w)
        img.alpha_composite(ring)

    # The star: radial gradient from warm white to the accent.
    star_mask = Image.new("L", (s, s), 0)
    long_r = 0.36 if px >= 32 else 0.4
    ImageDraw.Draw(star_mask).polygon(star(s, 0.5, 0.5, long_r, 0.085), fill=255)
    rad = Image.new("RGBA", (s, s))
    rd = ImageDraw.Draw(rad)
    steps = 64
    for i in range(steps, 0, -1):
        t = i / steps
        r = t * s * 0.4
        rd.ellipse([s / 2 - r, s / 2 - r, s / 2 + r, s / 2 + r], fill=lerp(STAR_IN, STAR_OUT, t) + (255,))
    img.paste(rad, (0, 0), star_mask)

    # A small diagonal sparkle, as in a nova's flare.
    if px >= 24:
        small = Image.new("L", (s, s), 0)
        ImageDraw.Draw(small).polygon(star(s, 0.5, 0.5, 0.17, 0.05, rot=-math.pi / 4), fill=180)
        img.paste(Image.new("RGBA", (s, s), STAR_IN + (255,)), (0, 0), ImageChops.multiply(small, star_mask.point(lambda v: 255 - v)))

    return img.resize((px, px), Image.LANCZOS)


def main():
    icons = ROOT / "src-tauri" / "icons"
    sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
    frames = [render(n) for n in sizes]
    # Classic 32-bit bitmaps in the .ico: the taskbar, Alt+Tab and LoadImage read them at every size; PNG entries
    # below 256 px showed as a broken square on the taskbar (D-036).
    frames[-1].save(icons / "icon.ico", sizes=[(n, n) for n in sizes], append_images=frames[:-1], bitmap_format="bmp")
    render(512).save(icons / "icon.png")
    public = ROOT / "public"
    public.mkdir(exist_ok=True)
    render(128).save(public / "logo.png")
    print("icons written")


if __name__ == "__main__":
    main()
