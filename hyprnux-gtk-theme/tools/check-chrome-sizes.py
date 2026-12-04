#!/usr/bin/env python3
"""Fail when the window controls' sizes drift from hyprnux-ui's.

    check-chrome-sizes.py <compiled gtk3 css> <gtk4 hyprnux-layer.css>

hyprnux-ui's `DEFAULT_CHROME_DOT` (hyprnux-ui/src/tokens/sizing.rs) is the
single source: the dot, and the cell `round(dot * 5 / 3)` (`Sizing::with_chrome_dot`).
GTK3: min-width + horizontal padding is the cell, the dot gradient is dot-sized.
GTK4: the button is dot-wide, its image and icon dot-sized, and button + padding +
border-spacing is the cell. Skipped (exit 77, meson's skip) when
hyprnux-ui's sizing.rs is not next to this package, as in a copy of this
folder alone.
"""

import re
import sys
from pathlib import Path

# hyprnux-inputs: packages/hyprnux-ui/src/tokens/sizing.rs
SIZING = Path(__file__).resolve().parents[2] / "hyprnux-ui/src/tokens/sizing.rs"


def rule(css, selector):
    """Declarations of the first rule whose selector list is exactly `selector`."""
    css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
    for m in re.finditer(r"([^{}]+)\{([^{}]*)\}", css):
        if m.group(1).strip() == selector:
            return dict(
                (k.strip(), v.strip())
                for k, v in (d.split(":", 1) for d in m.group(2).split(";") if ":" in d)
            )
    raise SystemExit(f"check-chrome-sizes: no rule {selector!r}")


def px(value):
    m = re.fullmatch(r"(-?[\d.]+)(?:px)?", value)
    if not m:
        raise SystemExit(f"check-chrome-sizes: {value!r} is not a px length")
    return float(m.group(1))


def padding_x(value):
    parts = [px(p) for p in value.split()]
    left = parts[{1: 0, 2: 1, 3: 1, 4: 3}[len(parts)]]
    right = parts[1] if len(parts) > 1 else parts[0]
    return left + right


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    if not SIZING.is_file():
        print(f"skip: {SIZING} not found (hyprnux-ui is not next to this package)")
        return 77
    m = re.search(r"DEFAULT_CHROME_DOT: f32 = ([\d.]+);", SIZING.read_text())
    if not m:
        sys.exit(f"check-chrome-sizes: no DEFAULT_CHROME_DOT in {SIZING}")
    dot = float(m.group(1))
    cell = round(dot * 5 / 3)
    gtk3, gtk4 = (Path(p).read_text() for p in sys.argv[1:])
    errors = []

    b3 = rule(gtk3, "button.titlebutton:not(.appmenu)" + ":not(.hx-)" * 6)
    if px(b3["min-width"]) + padding_x(b3["padding"]) != cell:
        errors.append(f"GTK3 title button is {px(b3['min-width']) + padding_x(b3['padding']):g}px wide, cell is {cell}")
    if b3["background-size"] != f"{dot:g}px {dot:g}px":
        errors.append(f"GTK3 dot is {b3['background-size']}, dot is {dot:g}px")

    wc = rule(gtk4, "windowcontrols")
    b4 = rule(gtk4, "windowcontrols > button:not(.flat):not(.raised):not(.suggested-action)"
                    ":not(.destructive-action):not(.opaque)")
    im = rule(gtk4, "windowcontrols > button > image")
    for name, value in (("button min-width", b4["min-width"]), ("image min-width", im["min-width"]),
                        ("image min-height", im["min-height"]), ("-gtk-icon-size", im["-gtk-icon-size"])):
        if px(value) != dot:
            errors.append(f"GTK4 {name} is {value}, dot is {dot:g}px")
    pitch = px(b4["min-width"]) + padding_x(b4["padding"]) + px(wc["border-spacing"])
    if pitch != cell:
        errors.append(f"GTK4 dots are {pitch:g}px apart, cell is {cell}")

    for e in errors:
        print(f"check-chrome-sizes: {e}", file=sys.stderr)
    if errors:
        return 1
    print(f"check-chrome-sizes: dot {dot:g}px, cell {cell}px in GTK3 and GTK4")
    return 0


if __name__ == "__main__":
    sys.exit(main())
