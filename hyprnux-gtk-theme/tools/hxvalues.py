"""Shared helpers for the tools that turn the values model into GTK files.

The model is `values/defaults.json` (or a generated file of the same shape),
see docs/third-party-theming.md, "What is the values file?".
"""

import json
import re
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
DEFAULTS = PACKAGE / "values" / "defaults.json"
MODES = ("light", "dark")
RADII = ("small", "medium", "large")


def load(path):
    with open(path, encoding="utf-8") as f:
        values = json.load(f)
    if values.get("version") != 1:
        raise SystemExit(f"{path}: unsupported values version {values.get('version')!r}")
    return values


def kebab(key):
    """accentStrong -> accent-strong"""
    return re.sub(r"(?<!^)(?=[A-Z])", "-", key).lower()


def snake(key):
    """accentStrong -> accent_strong"""
    return kebab(key).replace("-", "_")


def css_color(hex8, alpha_scale=1.0):
    """`#RRGGBBAA` -> `rgba(r, g, b, a)`, the alpha byte scaled by `alpha_scale` first.

    GTK3 CSS does not parse 8-digit hex, so every GTK file uses rgba().
    """
    h = hex8.lstrip("#")
    if len(h) == 6:
        h += "ff"
    if len(h) != 8:
        raise ValueError(f"bad color {hex8!r}")
    r, g, b, a = (int(h[i : i + 2], 16) for i in (0, 2, 4, 6))
    a = round(a * alpha_scale)
    alpha = f"{a / 255:.3f}".rstrip("0").rstrip(".") or "0"
    return f"rgba({r}, {g}, {b}, {alpha})"


# Hover and pressed overlays of the flat secondary button (hyprnux-ui: 6% toward white in
# dark mode, toward black in light mode; 8% toward black in both).
FLAT_HOVER = {"dark": "rgba(255, 255, 255, 0.06)", "light": "rgba(0, 0, 0, 0.06)"}
FLAT_PRESSED = "rgba(0, 0, 0, 0.08)"


def secondary_colors(values, mode):
    """The secondary action button's colors in `mode`, `(name, css)` in a fixed order:
    flat (the Regular tier with a hairline, overlays on hover and press) or raised (the
    `raisedButton` paint, every state its own fill, no overlay)."""
    c = values["colors"][mode]
    if values.get("secondaryButton") == "raised":
        r = values["raisedButton"][mode]
        return [
            ("fill", css_color(r["fill"])),
            ("fill-hover", css_color(r["fillHover"])),
            ("fill-pressed", css_color(r["fillPressed"])),
            ("fill-disabled", css_color(r["fillDisabled"])),
            ("edge", css_color(r["edge"])),
            ("edge-hover", css_color(r["edge"])),
            ("overlay-hover", "rgba(0, 0, 0, 0)"),
            ("overlay-pressed", "rgba(0, 0, 0, 0)"),
            ("shadow", css_color(r["shadow"])),
            ("shadow-pressed", css_color(r["shadowPressed"])),
        ]
    regular = css_color(c["surfaceRegular"])
    return [
        ("fill", regular),
        ("fill-hover", regular),
        ("fill-pressed", regular),
        ("fill-disabled", css_color(c["surfaceRegular"], alpha_scale=0.6)),
        ("edge", css_color(c["borderSubtle"])),
        ("edge-hover", css_color(c["borderEmphasis"])),
        ("overlay-hover", FLAT_HOVER[mode]),
        ("overlay-pressed", FLAT_PRESSED),
        ("shadow", "rgba(0, 0, 0, 0)"),
        ("shadow-pressed", "rgba(0, 0, 0, 0)"),
    ]


def secondary_geometry(values):
    """`(radius, offset, offset pressed, blur)` of the secondary button for GTK4: a pill for
    raised, the medium radius for flat. The shadow lengths are raised's, in px (no shadow
    shows for flat: its colors are transparent)."""
    r = values["raisedButton"]["light"]
    radius = "9999px" if values.get("secondaryButton") == "raised" else f"{values['radii']['medium']}px"
    return radius, f"{r['shadowOffsetY']}px", f"{r['shadowOffsetYPressed']}px", f"{r['shadowBlur']}px"


# With windowTitle off: the title of the bar GTK draws on a window without a header bar of
# its own, hidden like the title of Hyprnux's own apps. Header bars an app builds itself
# keep theirs. Only in the files write-values.py writes, never in the theme's built-in
# defaults: those could not be undone by a values file that shows the title.
WINDOW_TITLE_HIDDEN = (
    "\n/* showWindowTitle off: the title bar GTK draws itself has no title. */\n"
    ".titlebar.default-decoration .title { opacity: 0; }\n"
)


def window_title_rule(values):
    """WINDOW_TITLE_HIDDEN when the values hide window titles (a file without the key: hidden)."""
    return "" if values.get("windowTitle", False) else WINDOW_TITLE_HIDDEN


def gtk4_custom_properties(values, banner):
    """`:root { --hx-* }` (light) and the dark set under prefers-color-scheme."""
    radius, offset, offset_pressed, blur = secondary_geometry(values)

    def block(mode, pad):
        lines = [f"{pad}--hx-{kebab(k)}: {css_color(v)};" for k, v in values["colors"][mode].items()]
        lines += [f"{pad}--hx-secondary-{n}: {v};" for n, v in secondary_colors(values, mode)]
        return "\n".join(lines)

    radii = "\n".join(f"  --hx-radius-{n}: {values['radii'][n]}px;" for n in RADII)
    radii += (f"\n  --hx-secondary-radius: {radius};\n  --hx-secondary-shadow-offset: {offset};"
              f"\n  --hx-secondary-shadow-offset-pressed: {offset_pressed};\n  --hx-secondary-shadow-blur: {blur};")
    return (
        f"{banner}\n"
        f":root {{\n{radii}\n{block('light', '  ')}\n}}\n\n"
        f"@media (prefers-color-scheme: dark) {{\n  :root {{\n{block('dark', '    ')}\n  }}\n}}\n"
    )
