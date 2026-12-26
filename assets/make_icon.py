"""Draws the app icon: the livery stripe as a speed curve. Run: python assets/make_icon.py"""
from PIL import Image, ImageDraw
S = 2048
img = Image.new("RGBA", (S, S))
body = Image.new("RGBA", (S, S), "#0f3049")
d = ImageDraw.Draw(body)
P = [(-300, 1560), (900, 1560), (1130, 1330), (1560, -300)]  # flat start, then climbs
def curve(w, color):
    for i in range(3001):
        t = i / 3000; u = 1 - t
        x, y = (u**3*a + 3*u*u*t*b + 3*u*t*t*c + t**3*e for a, b, c, e in zip(*P))
        d.ellipse((x - w/2, y - w/2, x + w/2, y + w/2), fill=color)
curve(760, "#1f7d53"); curve(610, "#080b0d"); curve(430, "#d2571b")
mask = Image.new("L", (S, S))
ImageDraw.Draw(mask).rounded_rectangle((0, 0, S - 1, S - 1), 440, fill=255)
img.paste(body, mask=mask)
img.resize((1024, 1024), Image.LANCZOS).save("assets/icon.png")
