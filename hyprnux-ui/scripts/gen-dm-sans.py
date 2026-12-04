#!/usr/bin/env python3
"""Static DM Sans faces (nine weights, upright and italic) for `assets/fonts/`.

The upstream project ships DM Sans as two variable fonts only, `DMSans[opsz,wght].ttf` and
`DMSans-Italic[opsz,wght].ttf`, in https://github.com/google/fonts/tree/main/ofl/dmsans
(version 4.004). Each face written here is one of those pinned at opsz=14 (the text optical
size) and one weight, with uniform name-table entries: family "DM Sans" (IDs 1 and 16) and
the style in IDs 2 and 17, so font matching treats it like any other static family.

Usage:
    pip install fonttools
    python3 scripts/gen-dm-sans.py <upstream dir> <out dir> <reference Regular .ttf>

`<upstream dir>` holds the two variable fonts above; `<out dir>` is normally
`assets/fonts/`. The head.modified timestamp of `<reference Regular .ttf>` (the committed
`assets/fonts/DMSans-Regular.ttf`) is stamped on every face, so a rerun reproduces the
committed files byte for byte.
"""
import io
import sys

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

WEIGHTS = {
    100: "Thin",
    200: "ExtraLight",
    300: "Light",
    400: "Regular",
    500: "Medium",
    600: "SemiBold",
    700: "Bold",
    800: "ExtraBold",
    900: "Black",
}

FS_ITALIC, FS_BOLD, FS_REGULAR = 1 << 0, 1 << 5, 1 << 6
MAC_BOLD, MAC_ITALIC = 1 << 0, 1 << 1


def style_names(weight, italic):
    """(subfamily, PostScript suffix): ("SemiBold Italic", "SemiBoldItalic")."""
    name = WEIGHTS[weight]
    if not italic:
        return name, name
    if weight == 400:
        return "Italic", "Italic"
    return f"{name} Italic", f"{name}Italic"


def face(upstream, weight, italic, modified):
    file_name = "DMSans-Italic[opsz,wght].ttf" if italic else "DMSans[opsz,wght].ttf"
    src = f"{upstream}/{file_name}"
    font = instancer.instantiateVariableFont(
        TTFont(src), {"opsz": 14, "wght": weight}, updateFontNames=True
    )
    sub, ps = style_names(weight, italic)
    full = "DM Sans" if sub == "Regular" else f"DM Sans {sub}"
    psname = f"DMSans-{ps}"
    unique = "4.004;GOOG;DMSans-14pt" + ("" if ps == "Regular" else ps)
    name = font["name"]
    for platform, enc, lang in ((3, 1, 0x409), (1, 0, 0)):
        for name_id, value in (
            (1, "DM Sans"),
            (2, sub),
            (4, full),
            (6, psname),
            (16, "DM Sans"),
            (17, sub),
        ):
            name.setName(value, name_id, platform, enc, lang)
    name.setName(unique, 3, 3, 1, 0x409)

    os2, head = font["OS/2"], font["head"]
    os2.usWeightClass = weight
    sel = os2.fsSelection & ~(FS_ITALIC | FS_BOLD | FS_REGULAR)
    mac = head.macStyle & ~(MAC_BOLD | MAC_ITALIC)
    # Every upright face carries REGULAR; only the RIBBI bold and the italics are marked the
    # standard way.
    if italic:
        sel |= FS_ITALIC
        mac |= MAC_ITALIC
    elif weight != 700:
        sel |= FS_REGULAR
    if weight == 700:
        sel |= FS_BOLD
        mac |= MAC_BOLD
    os2.fsSelection = sel
    head.macStyle = mac
    head.modified = modified
    font.recalcTimestamp = False

    out = io.BytesIO()
    font.save(out)
    return f"DMSans-{ps}.ttf", out.getvalue()


def main():
    upstream, out_dir, reference = sys.argv[1:4]
    modified = TTFont(reference)["head"].modified
    for italic in (False, True):
        for weight in WEIGHTS:
            file_name, data = face(upstream, weight, italic, modified)
            with open(f"{out_dir}/{file_name}", "wb") as f:
                f.write(data)
            print(f"{file_name} {len(data)}")


if __name__ == "__main__":
    main()
