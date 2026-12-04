#!/usr/bin/env python3
"""Generate the GTK3 radius layer that hyprnux-desktop-sync writes for a roundness other than 1.0.

    gen-radius-layer.py            rewrite the layer template
    gen-radius-layer.py --check    exit 1 when the committed template is not what the theme gives

GTK3 CSS has no var(), so the theme's corner radii are baked at build time from
values/defaults.json (roundness 1.0). To follow another roundness, desktop-sync appends
to gtk-3.0/hyprnux.css every rule of the compiled theme that sets a corner radius
(`border-*radius`, `-gtk-outline-*radius`), only those declarations, in the theme's
order. The user's CSS outranks the theme whatever the selectors, so the layer carries
every radius declaration, the fixed ones too: a fixed radius (a linked button's square
inner corners, a pill) still wins over a token one exactly as in the theme.

The radii that come from the tokens are found by compiling the two GTK3 sheets four
times, once with the built-in radii and once with each of small, medium and large moved
by 100px: a length that moves with one of them is that token plus a fixed offset
(the focus ring is medium + 2px). They become `@small@`, `@medium+2@`, `@medium-4@`...
in the template; hyprnux-desktop-sync and write-values.py put the scaled radius there,
never below 0px. Both sheets must give the same layer (the dark one only changes colors).

The template's first line names the built-in radii (values/defaults.json); it is not
written out. At those radii the theme already draws the right corners, so nothing is
written: an account at roundness 1.0 gets no layer.

Needs sass, like the theme's build. Writes the template to
hyprnux-desktop-sync/src/gtk3-radius-layer.css (embedded by the crate).
"""

import argparse
import importlib.util
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import hxvalues as hx

PKG = Path(__file__).resolve().parent.parent
# hyprnux-inputs: packages/hyprnux-desktop-sync/src/gtk3-radius-layer.css
TEMPLATE = PKG.parent / "hyprnux-desktop-sync/src/gtk3-radius-layer.css"
SHEETS = ("gtk.scss", "gtk-dark.scss")
STEP = 100
RADIUS_PROPERTY = re.compile(
    r"^(border(-(top|bottom)-(left|right))?-radius|-gtk-outline(-(top|bottom)-(left|right))?-radius)$"
)
PX = re.compile(r"(-?\d+(?:\.\d+)?)px")
HEADER = "/* Corner radii of the GTK3 theme at this roundness (GTK3 CSS has no var()). */\n"
BASE_LINE = "/* gen-radius-layer.py, built-in radii: small {small} medium {medium} large {large} */\n"


def scss_tokens(values):
    """The theme's _tokens.scss for these values (gen-defaults.py's own output)."""
    spec = importlib.util.spec_from_file_location("gen_defaults", PKG / "tools/gen-defaults.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.scss(values)


def compile_sheets(values, work):
    """{sheet: css} for the two GTK3 entry files compiled with these values' tokens."""
    work.mkdir(parents=True, exist_ok=True)
    (work / "_tokens.scss").write_text(scss_tokens(values), encoding="utf-8")
    out = {}
    for sheet in SHEETS:
        target = work / sheet.replace(".scss", ".css")
        subprocess.run(
            [
                "sass",
                "--no-source-map",
                f"--load-path={PKG / 'upstream/sass'}",
                f"--load-path={PKG / 'src/gtk3'}",
                f"--load-path={work}",
                str(PKG / "src/gtk3" / sheet),
                str(target),
            ],
            check=True,
        )
        out[sheet] = target.read_text(encoding="utf-8")
    return out


def strip_comments(css):
    out, i, n = [], 0, len(css)
    while i < n:
        if css.startswith("/*", i):
            j = css.find("*/", i + 2)
            i = n if j < 0 else j + 2
        elif css[i] in "\"'":
            j = skip_string(css, i)
            out.append(css[i:j])
            i = j
        else:
            out.append(css[i])
            i += 1
    return "".join(out)


def skip_string(css, i):
    quote, j = css[i], i + 1
    while j < len(css) and css[j] != quote:
        j += 2 if css[j] == "\\" else 1
    return j + 1


def radius_rules(css):
    """[(selector, [(property, value)])]: the top-level rules that set a corner radius, in
    order, with only those declarations. Rules inside at-rules (keyframes) are left out."""
    css = strip_comments(css)
    found, stack, start, pos = [], [], 0, 0
    while pos < len(css):
        c = css[pos]
        if c in "\"'":
            pos = skip_string(css, pos)
            continue
        if c == "{":
            stack.append(css[start:pos].strip())
            start = pos + 1
        elif c == "}":
            body, head = css[start:pos], stack.pop()
            if not stack and not head.startswith("@"):
                decls = []
                for decl in body.split(";"):
                    if ":" in decl:
                        prop, value = (part.strip() for part in decl.split(":", 1))
                        if RADIUS_PROPERTY.match(prop):
                            decls.append((prop, value))
                if decls:
                    found.append((head, decls))
            start = pos + 1
        elif c == ";" and not stack:
            start = pos + 1
        pos += 1
    return found


def placeholder(base, moved):
    """The template text of one length: `@token@`, `@token+n@`, `@token-n@`, or `<n>px` when no
    token moves it."""
    value = float(base)
    hits = [name for name, m in moved.items() if float(m) != value]
    if not hits:
        return f"{base}px"
    if len(hits) > 1 or float(moved[hits[0]]) - value != STEP:
        raise SystemExit(f"error: {base}px does not follow one radius token by a fixed offset ({moved})")
    name = hits[0]
    offset = value - BUILT_IN[name]
    if offset != int(offset):
        raise SystemExit(f"error: {base}px is {name} plus a fractional offset")
    offset = int(offset)
    return "@" + name + ("" if offset == 0 else f"{offset:+d}") + "@"


def template_of(base_rules, moved_rules):
    lines = []
    for index, (selector, decls) in enumerate(base_rules):
        if "@" in selector:
            raise SystemExit(f"error: a selector holds '@', the template's placeholder mark: {selector}")
        lines.append(f"{selector} {{")
        for d, (prop, value) in enumerate(decls):
            others = {name: rules[index][1][d][1] for name, rules in moved_rules.items()}
            for name, rules in moved_rules.items():
                if rules[index][0] != selector or rules[index][1][d][0] != prop:
                    raise SystemExit(f"error: moving {name} changed the rules, not only their lengths")
            parts = PX.split(value)
            moved_parts = {name: PX.split(v) for name, v in others.items()}
            out = []
            for k, part in enumerate(parts):
                if k % 2 == 0:
                    out.append(part)
                else:
                    out.append(placeholder(part, {name: mp[k] for name, mp in moved_parts.items()}))
            lines.append(f"  {prop}: {''.join(out)};")
        lines.append("}")
    return BASE_LINE.format(**BUILT_IN) + HEADER + "\n".join(lines) + "\n"


def build(work=None):
    defaults = json.loads(Path(hx.DEFAULTS).read_text(encoding="utf-8"))
    global BUILT_IN
    BUILT_IN = dict(defaults["radii"])
    if work is not None:
        Path(work).mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="gen-radius-layer.", dir=work) as tmp:
        tmp = Path(tmp)
        base = compile_sheets(defaults, tmp / "base")
        moved = {}
        for name in hx.RADII:
            values = json.loads(json.dumps(defaults))
            values["radii"][name] += STEP
            moved[name] = compile_sheets(values, tmp / name)
    layers = {}
    for sheet in SHEETS:
        base_rules = radius_rules(base[sheet])
        moved_rules = {name: radius_rules(css[sheet]) for name, css in moved.items()}
        if any(len(r) != len(base_rules) for r in moved_rules.values()):
            raise SystemExit("error: moving a radius changed which rules set one")
        layers[sheet] = template_of(base_rules, moved_rules)
    if layers[SHEETS[0]] != layers[SHEETS[1]]:
        raise SystemExit("error: gtk.css and gtk-dark.css set different radii: one layer cannot serve both")
    return layers[SHEETS[0]]


BUILT_IN = {}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--check", action="store_true", help="compare with the committed template, write nothing")
    ap.add_argument("--work", help="folder for the compiled sheets (default: the system's temporary folder)")
    a = ap.parse_args()
    text = build(a.work)
    if a.check:
        current = TEMPLATE.read_text(encoding="utf-8") if TEMPLATE.exists() else None
        if current != text:
            print(f"error: {TEMPLATE} is not what the theme gives; run tools/gen-radius-layer.py", file=sys.stderr)
            return 1
        print(f"ok: {TEMPLATE.name} matches the theme ({text.count(chr(10) + '}')} rules)")
        return 0
    TEMPLATE.write_text(text, encoding="utf-8")
    print(f"wrote {TEMPLATE}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
