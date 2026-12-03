"""Build `PostrinchBlankTest.ttf`, the face the rule field's tests add to
the window's fonts: it draws U+1D159 MUSICAL SYMBOL NULL NOTEHEAD as an empty
glyph with an advance, as Noto Music and FreeSerif do, so the tests see a
blank character on every host whatever fonts it has.

    uv run --no-project --with fonttools==4.67.0 python -I make_blank_font.py

Glyphs:

- `.notdef`: a box.
- space: empty.
- U+1D159: EMPTY, with the advance of a notehead.

The `head` timestamps are fixed, so a rerun writes the same bytes.
"""

import os

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

UPM = 1000
FAMILY = "Postrinch Blank Test"


def box():
    pen = TTGlyphPen(None)
    pen.moveTo((100, 0))
    pen.lineTo((100, 700))
    pen.lineTo((500, 700))
    pen.lineTo((500, 0))
    pen.closePath()
    return pen.glyph()


def empty():
    return TTGlyphPen(None).glyph()


def main():
    order = [".notdef", "space", "nullnotehead"]
    fb = FontBuilder(UPM, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap({0x20: "space", 0x1D159: "nullnotehead"})
    fb.setupGlyf({".notdef": box(), "space": empty(), "nullnotehead": empty()})
    fb.setupHorizontalMetrics(
        {".notdef": (600, 100), "space": (250, 0), "nullnotehead": (600, 0)}
    )
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": FAMILY, "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
    fb.setupPost()
    fb.font["head"].created = fb.font["head"].modified = 3_600_000_000
    here = os.path.dirname(os.path.abspath(__file__))
    fb.save(os.path.join(here, "PostrinchBlankTest.ttf"))


if __name__ == "__main__":
    main()
