"""Draws Action/Assets.xcassets/AppIcon.appiconset/glyph.png: python3 icons.py"""
# The arrow into a tray of the app (Android's ic_down), black on transparent: iOS uses only the shape.
from PIL import Image, ImageDraw
S, K = 1024, 4                      # final size, supersampling
W = S * K
unit = S * 0.56 / 18 * K            # the glyph is 18 units tall in its 24-unit box
stroke = 2.3 * unit
def p(x, y): return (W / 2 + (x - 12) * unit, W / 2 + (y - 12.25) * unit)
img = Image.new("RGBA", (W, W), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
def line(*pts):
    pts = [p(*q) for q in pts]
    d.line(pts, fill=(0, 0, 0, 255), width=round(stroke), joint="curve")
    for x, y in pts: d.ellipse((x - stroke / 2, y - stroke / 2, x + stroke / 2, y + stroke / 2), fill=(0, 0, 0, 255))
line((12, 4), (12, 15))
line((7, 10.5), (12, 15.5), (17, 10.5))
line((5, 20), (19, 20))
import os
os.chdir(os.path.dirname(os.path.abspath(__file__)))
img.resize((S, S), Image.LANCZOS).save("Action/Assets.xcassets/AppIcon.appiconset/glyph.png")
