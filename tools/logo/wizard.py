"""The pictures of the installer: `python wizard.py lens.png ../../installer`. See-through, so they go with light and dark."""
import sys
from PIL import Image
logo = Image.open(sys.argv[1]).convert("RGBA")
def put(size, share, name):
    side = round(min(size) * share); a = logo.convert("RGBa").resize((side, side), Image.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", size, (0, 0, 0, 0)); out.paste(a, ((size[0] - side) // 2, (size[1] - side) // 2)); out.save(f"{sys.argv[2]}/{name}.bmp")
for scale, large, small in ((100, (164, 314), 55), (125, (205, 392), 68), (150, (246, 471), 82), (175, (287, 549), 96), (200, (328, 628), 110)):
    put(large, .72, f"wizard-{scale}"); put((small, small), .96, f"wizard-small-{scale}")
