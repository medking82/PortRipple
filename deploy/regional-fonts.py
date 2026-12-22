"""Adds new characters of the interface text to the bundled fonts.

Regular.otf and Bold.otf hold the Simplified Chinese forms. TC-*.otf and JP-*.otf
hold only the characters that are drawn differently there. Run it again after
changing the interface text:

    uv run --no-project --with fonttools python deploy/regional-fonts.py [Noto CJK folder]
"""
import pathlib
import sys

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTCollection, TTFont

source = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "/usr/share/fonts/opentype/noto")
fonts = pathlib.Path(__file__).resolve().parent.parent / "src/desktop/fonts"
texts = "".join(f.read_text() for f in (fonts.parent / "lang").glob("*.txt"))
for weight in ("Regular", "Bold"):
    font = TTCollection(source / f"NotoSansCJK-{weight}.ttc").fonts[2]
    chars = set(TTFont(fonts / f"{weight}.otf").getBestCmap())
    chars |= {ord(c) for c in texts if ord(c) > 0x2000 and ord(c) in font.getBestCmap()}
    subsetter = Subsetter(Options(layout_features=[], name_IDs=[], notdef_outline=False, hinting=False))
    subsetter.populate(unicodes=chars)
    subsetter.subset(font)
    for i, text in {1: f"SwitchUI{weight}", 2: weight, 6: f"SwitchUI-{weight}"}.items():
        font["name"].setName(text, i, 3, 1, 0x409)
    font.save(fonts / f"{weight}.otf")
    bundled = set(TTFont(fonts / f"{weight}.otf").getBestCmap())
    simplified = TTCollection(source / f"NotoSansCJK-{weight}.ttc").fonts[2].getBestCmap()
    for region, face in (("JP", 0), ("TC", 3)):
        font = TTCollection(source / f"NotoSansCJK-{weight}.ttc").fonts[face]
        cmap = font.getBestCmap()
        chars = [c for c in bundled if c > 0x2000 and c in cmap and cmap[c] != simplified.get(c)]
        options = Options(layout_features=[], name_IDs=[], notdef_outline=False, hinting=False)
        options.drop_tables += ["BASE", "VORG", "vhea", "vmtx", "GSUB", "GPOS", "GDEF"]
        subsetter = Subsetter(options)
        subsetter.populate(unicodes=chars)
        subsetter.subset(font)
        for i, text in {1: f"SwitchUI {region}", 2: weight, 6: f"SwitchUI{region}-{weight}"}.items():
            font["name"].setName(text, i, 3, 1, 0x409)
        top = font["CFF "].cff
        top.fontNames[0] = f"SwitchUI{region}-{weight}"
        for key in ("FullName", "FamilyName", "Notice", "Weight"):
            top.topDictIndex[0].rawDict.pop(key, None)
        out = fonts / f"{region}-{weight}.otf"
        font.save(out)
        print(out.name, len(chars), "characters,", out.stat().st_size, "bytes")

# Linux may have no font for these scripts. The files cover the interface text.
for script, file, first, last in (
    ("Thai", "SansThai", 0x0E00, 0x0E7F),
    ("Devanagari", "SansDevanagari", 0x0900, 0x097F),
    ("Vietnamese", "Sans", 0x1EA0, 0x1EFF),
):
    font = TTFont(source.parent.parent / f"truetype/noto/Noto{file}-Regular.ttf")
    chars = {ord(c) for c in texts if first <= ord(c) <= last}
    if script != "Vietnamese":
        chars |= {0x25CC, 0x200C, 0x200D}
    options = Options(name_IDs=[0, 1, 2, 13, 14], notdef_outline=False, hinting=False)
    if script == "Vietnamese":
        options.layout_features = []
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=chars)
    subsetter.subset(font)
    out = fonts / f"{script}.ttf"
    font.save(out)
    print(out.name, len(chars), "characters,", out.stat().st_size, "bytes")
