"""Build the web and AppKit versions of Chord Symbols with Python and fonttools[woff]."""

from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.misc.timeTools import timestampSinceEpoch
from fontTools.pens.ttGlyphPen import TTGlyphPen


def caps_space_glyph():
    pen = TTGlyphPen(None)
    stem_left, stem_right = 310, 690
    arrow_bottom = 280
    gap = 120
    stroke = 76

    # Caps Lock arrow, with a counter wound in the opposite direction.
    pen.moveTo((stem_left + 24, arrow_bottom))
    pen.qCurveTo((stem_left, arrow_bottom), (stem_left, arrow_bottom + 24))
    pen.lineTo((stem_left, 468))
    pen.qCurveTo((stem_left, 480), (stem_left - 12, 480))
    pen.lineTo((190, 480))
    pen.qCurveTo((156, 480), (180, 504))
    pen.lineTo((482, 806))
    pen.qCurveTo((500, 824), (518, 806))
    pen.lineTo((820, 504))
    pen.qCurveTo((844, 480), (810, 480))
    pen.lineTo((stem_right + 12, 480))
    pen.qCurveTo((stem_right, 480), (stem_right, 468))
    pen.lineTo((stem_right, arrow_bottom + 24))
    pen.qCurveTo((stem_right, arrow_bottom), (stem_right - 24, arrow_bottom))
    pen.closePath()

    pen.moveTo((stem_left + stroke, arrow_bottom + stroke))
    pen.lineTo((stem_right - stroke, arrow_bottom + stroke))
    pen.lineTo((stem_right - stroke, 544))
    pen.qCurveTo((stem_right - stroke, 556), (stem_right - stroke + 12, 556))
    pen.lineTo((639, 556))
    pen.qCurveTo((652, 556), (643, 565))
    pen.lineTo((507, 701))
    pen.qCurveTo((500, 708), (493, 701))
    pen.lineTo((357, 565))
    pen.qCurveTo((348, 556), (361, 556))
    pen.lineTo((stem_left + stroke - 12, 556))
    pen.qCurveTo((stem_left + stroke, 556), (stem_left + stroke, 544))
    pen.closePath()

    # Spacebar. The inside walls and floor use the same clearance from the stem.
    left = stem_left - gap
    right = stem_right + gap
    floor = arrow_bottom - gap
    end = arrow_bottom + gap
    cap_radius = stroke // 2
    corner = 20

    pen.moveTo((left - stroke, end - cap_radius))
    pen.qCurveTo((left - stroke, end), (left - cap_radius, end))
    pen.qCurveTo((left, end), (left, end - cap_radius))
    pen.lineTo((left, floor + corner))
    pen.qCurveTo((left, floor), (left + corner, floor))
    pen.lineTo((right - corner, floor))
    pen.qCurveTo((right, floor), (right, floor + corner))
    pen.lineTo((right, end - cap_radius))
    pen.qCurveTo((right, end), (right + cap_radius, end))
    pen.qCurveTo((right + stroke, end), (right + stroke, end - cap_radius))
    pen.lineTo((right + stroke, floor - stroke + 44))
    pen.qCurveTo((right + stroke, floor - stroke), (right + stroke - 44, floor - stroke))
    pen.lineTo((left - stroke + 44, floor - stroke))
    pen.qCurveTo((left - stroke, floor - stroke), (left - stroke, floor - stroke + 44))
    pen.closePath()
    return pen.glyph()


def build_font():
    font = FontBuilder(1000, isTTF=True)
    font.setupGlyphOrder([".notdef", "capsSpace"])
    font.setupCharacterMap({0xE000: "capsSpace"})
    font.setupGlyf({".notdef": TTGlyphPen(None).glyph(), "capsSpace": caps_space_glyph()})
    font.setupHorizontalMetrics({".notdef": (1000, 0), "capsSpace": (1000, 114)})
    font.setupHorizontalHeader(ascent=950, descent=-50)
    font.setupNameTable({
        "familyName": "Chord Symbols",
        "styleName": "Regular",
        "uniqueFontIdentifier": "Chord Symbols Regular 1.0",
        "psName": "ChordSymbols-Regular",
        "version": "Version 1.0",
    })
    font.setupOS2(sTypoAscender=950, sTypoDescender=-50, usWinAscent=950, usWinDescent=50)
    font.setupPost()
    font.font["head"].created = font.font["head"].modified = timestampSinceEpoch(0)
    font.font.recalcTimestamp = False
    font.save(Path(__file__).with_name("ChordSymbols.ttf"))
    font.font.flavor = "woff2"
    font.save(Path(__file__).with_name("ChordSymbols.woff2"))


if __name__ == "__main__":
    build_font()
