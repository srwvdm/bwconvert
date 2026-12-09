#!/usr/bin/env python3
"""Tekent het icoon van negconvert: de omtrek van een Nikon F2 Photomic met de DP-12-zoeker en een Nikkor 50mm f/1.4,
van voren gezien, op een donker vlak met afgeronde hoeken. De vormen zijn getekend naar een foto van een F2 Photomic.

Maakt negconvert.svg, de PNG's in alle formaten en icon-256.rgba (voor het venster) in de map van dit script.
De vormen staan één keer in SHAPES (en de tekst op de lensring in LENS_TEXT), in "cameraeenheden" (ongeveer 1 eenheid
= 0,3 mm op de camera, x vanaf het midden van de lens); daaruit komen de SVG en de PNG's.
Gebruik: python3 make_icon.py   (alleen Pillow nodig)
"""
import math
import os
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
BG = (32, 42, 53)        # donker blauwgrijs
LIGHT = (236, 234, 227)  # het silhouet
SIZE = 512
S = 0.63                 # eenheden -> pixels
TX, TY = 256.0, 88.4     # waar het midden van de lens (x = 0) en y = 0 op het vlak komen
FONT = "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"


def bezier(p0, p1, p2, n=24):
    """Punten van een kwadratische bezier, voor PIL (de SVG gebruikt Q)."""
    return [((1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t * t * p2[0],
             (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t * t * p2[1]) for t in (i / n for i in range(1, n + 1))]


# De DP-12: de naamplaat vooraan, het schuine dak, en links ervoor de ring met de sluitertijden (op een echte F2 een stomp stuk tegen het prisma).
ROOF_PATH = "M-118 144 L-62 56 Q-56 42 -42 42 L42 42 Q56 42 62 56 L118 144 Z"
ROOF_POINTS = ([(-118, 144), (-62, 56)] + bezier((-62, 56), (-56, 42), (-42, 42)) + [(42, 42)]
               + bezier((42, 42), (56, 42), (62, 56)) + [(118, 144)])

LENS = (0, 372)  # midden van de lens
# (soort, kleur, gegevens) van onder naar boven; 'bg' is een uitsnede in de achtergrondkleur
SHAPES = [
    ("rrect", "light", (-315, 168, 315, 240, 14)),      # de bovenplaat
    ("rrect", "light", (-306, 230, 306, 484, 22)),      # de body
    ("rrect", "light", (-131, 215, 131, 494, 28)),      # het spiegelhuis met de bajonet
    ("rrect", "light", (-123, 138, 123, 232, 6)),       # DP-12: de voorkant met de naamplaat
    ("path", "light", ROOF_PATH),                       # DP-12: het schuine dak
    ("rrect", "light", (-186, 98, -108, 198, 8)),       # de ring met de sluitertijden links van het dak: lager, breder, tegen het prisma
    ("rrect", "light", (-196, 76, -104, 104, 12)),      #   met de ASA-ring bovenop
    ("rrect", "light", (-134, 112, -96, 156, 4)),       #   en een schouder die hem aan het prisma vastzet
    ("rrect", "light", (-300, 146, -210, 190, 11)),     # terugspoelknop
    ("rrect", "light", (-206, 150, -168, 190, 8)),      #   en de knop ernaast
    ("rrect", "light", (152, 132, 236, 182, 12)),       # sluitertijdenknop
    ("rrect", "light", (132, 172, 258, 198, 10)),       #   en zijn voet
    ("circle", "bg", (-172, 288, 20)),                  # de dieptescherpteknop links
    ("circle", "light", (-172, 288, 11)),
    ("circle", "bg", (156, 360, 17)),                   # de flitsaansluiting rechts
    ("circle", "light", (156, 360, 9)),
    # de Nikkor 50mm f/1.4, van voren: loop om de body, loopring met tekst, voorring, glas
    ("circle", "bg", (LENS[0], LENS[1], 129)),
    ("circle", "light", (LENS[0], LENS[1], 122)),
    ("circle", "bg", (LENS[0], LENS[1], 99)),
    ("circle", "light", (LENS[0], LENS[1], 94)),
    ("circle", "bg", (LENS[0], LENS[1], 72)),
    ("circle", "light", (LENS[0], LENS[1], 48)),
    ("circle", "bg", (LENS[0], LENS[1], 45)),
    ("circle", "light", (LENS[0] - 26, LENS[1] - 28, 11)),   # de weerspiegeling in het glas
]

# de tekst op de lensring, boven langs de ring (donker op het licht van de ring)
LENS_TEXT = "NIKKOR-S Auto 1:1.4  f=50mm"
TEXT_R = 110.5   # straal van het midden van de letters
TEXT_PX = 17     # lettergrootte (eenheden)
# het opschrift op de voorkant van de DP-12
PLATE_TEXT, PLATE_PX, PLATE_BASE = "Nikon", 52, 205


def hexcolor(c):
    return "#%02x%02x%02x" % c


def svg():
    cx, cy = LENS
    parts = [f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {SIZE} {SIZE}" width="{SIZE}" height="{SIZE}">',
             '  <title>negconvert: Nikon F2 Photomic met DP-12 en Nikkor 50mm f/1.4</title>',
             f'  <rect width="{SIZE}" height="{SIZE}" rx="96" fill="{hexcolor(BG)}"/>',
             f'  <g transform="translate({TX} {TY}) scale({S})">']
    for kind, color, g in SHAPES:
        fill = hexcolor(BG if color == "bg" else LIGHT)
        if kind == "rrect":
            x0, y0, x1, y1, r = g
            parts.append(f'    <rect x="{x0}" y="{y0}" width="{x1 - x0}" height="{y1 - y0}" rx="{r}" fill="{fill}"/>')
        elif kind == "circle":
            parts.append(f'    <circle cx="{g[0]}" cy="{g[1]}" r="{g[2]}" fill="{fill}"/>')
        else:
            parts.append(f'    <path d="{g}" fill="{fill}"/>')
    # de tekst langs de bovenste helft van een cirkel; de basislijn ligt een halve letterhoogte onder het midden van de band
    base = TEXT_R - 0.36 * TEXT_PX
    parts.append(f'    <path id="ring" d="M{cx - base:.1f} {cy} A{base:.1f} {base:.1f} 0 0 1 {cx + base:.1f} {cy}" fill="none"/>')
    parts.append(f'    <text font-family="Liberation Sans, Arial, Helvetica, sans-serif" font-weight="bold" font-size="{TEXT_PX}" fill="{hexcolor(BG)}" text-anchor="middle">'
                 f'<textPath xlink:href="#ring" href="#ring" startOffset="50%">{LENS_TEXT}</textPath></text>')
    parts.append(f'    <text x="0" y="{PLATE_BASE}" font-family="Liberation Sans, Arial, Helvetica, sans-serif" font-weight="bold" font-size="{PLATE_PX}" fill="{hexcolor(BG)}" text-anchor="middle">{PLATE_TEXT}</text>')
    parts.append('  </g>')
    parts.append('</svg>')
    return "\n".join(parts) + "\n"


def px(x, y, k):
    return ((TX + x * S) * k, (TY + y * S) * k)


def ring_text(img, k):
    """De tekst letter voor letter langs de ring, op schaal k."""
    font = ImageFont.truetype(FONT, int(TEXT_PX * S * k))
    widths = [font.getlength(ch) / (S * k) for ch in LENS_TEXT]
    total = sum(widths) / TEXT_R   # hoek van de hele tekst
    angle = -total / 2
    side = int(TEXT_PX * S * k * 2)
    for ch, w in zip(LENS_TEXT, widths):
        mid = angle + (w / TEXT_R) / 2
        angle += w / TEXT_R
        if ch == " ":
            continue
        tile = Image.new("RGBA", (side, side), (0, 0, 0, 0))
        ImageDraw.Draw(tile).text((side / 2, side / 2), ch, font=font, fill=BG + (255,), anchor="mm")
        tile = tile.rotate(-math.degrees(mid), resample=Image.BICUBIC)
        x, y = px(LENS[0] + TEXT_R * math.sin(mid), LENS[1] - TEXT_R * math.cos(mid), k)
        img.alpha_composite(tile, (int(round(x - side / 2)), int(round(y - side / 2))))


def render(size):
    """Het icoon op size x size pixels, met 8x oversampling voor gladde randen."""
    k = 8
    big = SIZE * k
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, big - 1, big - 1), radius=96 * k, fill=BG + (255,))
    for kind, color, g in SHAPES:
        fill = (BG if color == "bg" else LIGHT) + (255,)
        if kind == "rrect":
            x0, y0, x1, y1, r = g
            (a, b), (c, e) = px(x0, y0, k), px(x1, y1, k)
            d.rounded_rectangle((a, b, c, e), radius=r * S * k, fill=fill)
        elif kind == "circle":
            cx, cy, r = g
            (a, b), (c, e) = px(cx - r, cy - r, k), px(cx + r, cy + r, k)
            d.ellipse((a, b, c, e), fill=fill)
        else:
            d.polygon([px(x, y, k) for x, y in ROOF_POINTS], fill=fill)
    ring_text(img, k)
    ImageDraw.Draw(img).text(px(0, PLATE_BASE, k), PLATE_TEXT, font=ImageFont.truetype(FONT, int(PLATE_PX * S * k)), fill=BG + (255,), anchor="ms")
    return img.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    with open(os.path.join(HERE, "negconvert.svg"), "w") as f:
        f.write(svg())
    for size in (16, 22, 24, 32, 48, 64, 96, 128, 256, 512, 1024):
        render(size).save(os.path.join(HERE, f"negconvert-{size}.png"))
    with open(os.path.join(HERE, "icon-256.rgba"), "wb") as f:
        f.write(render(256).tobytes())
    print("klaar:", HERE)
