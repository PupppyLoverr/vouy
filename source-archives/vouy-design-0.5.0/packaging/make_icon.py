#!/usr/bin/env python3
"""Draws the app icon and writes the SVG, PNG, ICO and ICNS files, and the picture of the Windows installer.

Needs Pillow, and Chrome or Chromium to turn the SVG into pixels.
Run it only when the icon changes. The results are in the repository.
"""
import math
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

from PIL import Image

OUT = pathlib.Path(__file__).resolve().parent.parent / "app/assets/icon"
WIZARD = pathlib.Path(__file__).resolve().parent / "windows/wizard.bmp"


def tile(cx, cy, r, n=5, steps=180):
    points = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        c, s = math.cos(t), math.sin(t)
        x = cx + r * math.copysign(abs(c) ** (2 / n), c)
        y = cy + r * math.copysign(abs(s) ** (2 / n), s)
        points.append(f"{x:.1f} {y:.1f}")
    return "M" + "L".join(points) + "Z"


def handle(x, y, side=76):
    return f'<rect x="{x - side / 2:g}" y="{y - side / 2:g}" width="{side}" height="{side}" rx="18" fill="#fff"/>'


def svg(r, shadow):
    k = r / 512
    corners = [(212, 288), (812, 288), (212, 736), (812, 736)]
    drop = f'<path d="{tile(512, 530, r)}" fill="#04102e" opacity=".34" filter="url(#blur)"/>' if shadow else ""
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
<defs>
<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#96DAFF"/><stop offset=".22" stop-color="#46A2FF"/><stop offset=".55" stop-color="#185CF0"/><stop offset="1" stop-color="#0A2082"/></linearGradient>
<radialGradient id="glow" cx=".5" cy="0" r=".7"><stop offset="0" stop-color="#fff" stop-opacity=".4"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></radialGradient>
<filter id="blur" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="20"/></filter>
</defs>
{drop}<path d="{tile(512, 512, r)}" fill="url(#sky)"/>
<path d="{tile(512, 512, r)}" fill="url(#glow)"/>
<g transform="translate(512 512) scale({k:g}) translate(-512 -512)">
<rect x="212" y="288" width="600" height="448" fill="#fff" fill-opacity=".12" stroke="#fff" stroke-width="26"/>
{"".join(handle(*c) for c in corners)}
<g transform="translate(332 418) scale(4.5)" fill="#fff"><path d="M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7M31 20Q40 28 49 20C49 32 31 32 31 20"/></g>
</g>
</svg>
'''


def chrome():
    for name in (os.environ.get("CHROME", ""), "google-chrome", "chromium", "chromium-browser"):
        if name and shutil.which(name):
            return name
    sys.exit("Set CHROME to a Chrome or Chromium program.")


def rasterize(source, target):
    with tempfile.TemporaryDirectory() as tmp:
        page = pathlib.Path(tmp, "icon.html")
        page.write_text(f"<body style='margin:0;background:transparent'>{source.replace('<svg ', '<svg width=1024 height=1024 ', 1)}")
        subprocess.run(
            [chrome(), "--headless", "--no-sandbox", "--disable-gpu", "--default-background-color=00000000", "--window-size=1024,1024", f"--user-data-dir={tmp}/profile", f"--screenshot={target}", page.as_uri()],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )


OUT.mkdir(parents=True, exist_ok=True)
full, mac = svg(512, False), svg(412, True)
(OUT / "vouy-design.svg").write_text(full)
rasterize(full, OUT / "vouy-design.png")
rasterize(mac, OUT / "vouy-design-mac.png")
# Icon themes on Linux have no folder for 1024 pixels.
Image.open(OUT / "vouy-design.png").resize((512, 512), Image.LANCZOS).save(OUT / "vouy-design-512.png", optimize=True)
Image.open(OUT / "vouy-design.png").save(OUT / "vouy-design.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
Image.open(OUT / "vouy-design-mac.png").save(OUT / "vouy-design.icns")
(OUT / "vouy-design-mac.png").unlink()
wizard = Image.new("RGB", (164, 314), "#F4F4F4")
small = Image.open(OUT / "vouy-design.png").convert("RGBA").resize((88, 88), Image.LANCZOS)
wizard.paste(small, (38, 113), small)
wizard.quantize(256).save(WIZARD)
