"""Writes data/widths.bin: how wide the printable ASCII letters of the built-in fonts are.

One byte per letter in 1/120 em, for the weights 400, 600, 700 and 800 of each family or its nearest one.
Needs fontTools. Run from the repository: python3 crates/vv-library/scripts/letter_widths.py
"""

import pathlib

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

FAMILIES = [
    "Geist", "GeistMono", "InstrumentSerif-Regular", "Anton-Regular", "BebasNeue-Regular", "PlayfairDisplay",
    "SpaceGrotesk", "Oswald", "Caveat", "Syne",
]
here = pathlib.Path(__file__).resolve().parent.parent
fonts = here.parent / "vv-render" / "assets" / "fonts"
out = bytearray()
for name in FAMILIES:
    for weight in (400, 600, 700, 800):
        font = TTFont(fonts / f"{name}.ttf")
        if "fvar" in font:
            axis = next(a for a in font["fvar"].axes if a.axisTag == "wght")
            font = instantiateVariableFont(font, {"wght": min(max(weight, axis.minValue), axis.maxValue)})
        em, cmap, widths = font["head"].unitsPerEm, font.getBestCmap(), font["hmtx"]
        for code in range(32, 127):
            glyph = cmap.get(code, ".notdef")
            out.append(min(255, round(widths[glyph][0] / em * 120)))
(here / "data" / "widths.bin").write_bytes(out)
print(len(out), "bytes")
