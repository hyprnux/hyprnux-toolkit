#!/usr/bin/env python3
"""Checks the themes tools/build-theme.py wrote in <dir>.

    tools/check-theme.py <dir>

Fails (exit 1, one line per problem) when a name a toolkit asks for is missing, a
link is absolute or leaves its theme (an inheriting theme may only link into the theme
it inherits), an inheriting theme lacks its Inherits or its own manifest name, an XCursor file lacks a size or animation
frame, a hotspot misses its shape at some size, the main arrow leans off the classic
axis, the two schemes differ in shape, the hyprcursor theme lacks a shape or an
alias, or one of its SVGs could make the compositor read outside the file (DOCTYPE,
entity, script, embedded content, or a reference not to the same file).
"""

import json
import math
import os
import re
import struct
import sys
import zipfile
from pathlib import Path

# hyprnux-inputs: -- theme_dir.parent below is the folder of the themes it checks, not a climb out of this package
ROOT = Path(__file__).resolve().parent.parent
XCURSOR_IMAGE = 0xFFFD0002

# Names a Wayland app can ask for (cursor-shape-v1, CSS names) plus the X11 names
# most toolkits still use: the same list as the other cursor packages.
REQUIRED = """default context-menu help pointer progress wait cell crosshair text
    vertical-text alias copy move no-drop not-allowed grab grabbing e-resize
    n-resize ne-resize nw-resize s-resize se-resize sw-resize w-resize
    ew-resize ns-resize nesw-resize nwse-resize col-resize row-resize
    all-scroll zoom-in zoom-out dnd-ask all-resize
    left_ptr xterm hand2 watch left_ptr_watch question_arrow fleur""".split()

# What Hyprland must never meet in a shipped SVG (it renders them with librsvg in the
# compositor): a DOCTYPE or entity, a script, embedded content, or a reference that
# is not to an element of the same file.
UNSAFE_SVG = re.compile(
    r"<!DOCTYPE|<!ENTITY|<script|<foreignObject|<image"
    r"""|href\s*=\s*["'](?!#)|url\(\s*(?!#)""",
    re.IGNORECASE,
)

# How far the main arrow leans from the vertical, in degrees. The axis is the direction from
# the hotspot to the middle of the opaque pixels (alpha >= 128) at the largest size. Measured
# this way Adwaita, Breeze and Bibata lean 20 to 25; by the bisector of the two edges leaving
# the tip, those three and the Apple style all lean 22 to 24.5.
ARROW_AXIS = 22.5
ARROW_AXIS_TOLERANCE = 2.0

problems = []


def problem(msg):
    problems.append(msg)


def read_xcursor(path):
    """[(nominal size, width, height, xhot, yhot, delay, alpha bytes)] in file order."""
    data = path.read_bytes()
    if data[:4] != b"Xcur":
        raise ValueError("not an XCursor file")
    (ntoc,) = struct.unpack_from("<I", data, 12)
    images = []
    for i in range(ntoc):
        kind, _, pos = struct.unpack_from("<III", data, 16 + 12 * i)
        if kind != XCURSOR_IMAGE:
            continue
        _, _, nominal, _, w, h, xhot, yhot, delay = struct.unpack_from("<9I", data, pos)
        pixels = struct.unpack_from(f"<{w * h}I", data, pos + 36)
        images.append((nominal, w, h, xhot, yhot, delay, bytes(p >> 24 for p in pixels)))
    return images


def hotspot_on_shape(w, xhot, yhot, alpha):
    """Whether the hotspot is on the shape: an opaque pixel at most 1.5 grid units
    away (the not-allowed hotspot sits in its 2-unit slash), or the center of the
    opaque area within a grid unit (crosshair and move have an empty middle)."""
    reach = max(1, round(1.5 * w / 24))
    for y in range(max(0, yhot - reach), min(w, yhot + reach + 1)):
        for x in range(max(0, xhot - reach), min(w, xhot + reach + 1)):
            if alpha[y * w + x] >= 128:
                return True
    opaque = [i for i, a in enumerate(alpha) if a >= 128]
    if not opaque:
        return False
    xs = [i % w for i in opaque]
    ys = [i // w for i in opaque]
    unit = max(1, w / 24)
    return (abs(xhot - (min(xs) + max(xs)) / 2) <= unit
            and abs(yhot - (min(ys) + max(ys)) / 2) <= unit)


def arrow_axis(w, xhot, yhot, alpha):
    """Degrees off vertical of the line from the hotspot to the centroid of the opaque
    pixels (positive: the arrow leans right of straight down)."""
    opaque = [i for i, a in enumerate(alpha) if a >= 128]
    cx = sum(i % w + 0.5 for i in opaque) / len(opaque)
    cy = sum(i // w + 0.5 for i in opaque) / len(opaque)
    return math.degrees(math.atan2(cx - (xhot + 0.5), cy - (yhot + 0.5)))


def check_links(theme_dir, inherited=None):
    """Every link is relative and stays in `theme_dir`, or in `inherited` (the theme an
    inheriting theme links to)."""
    homes = [theme_dir.resolve()] + ([inherited.resolve()] if inherited else [])
    for dirpath, dirnames, filenames in os.walk(theme_dir):
        for name in dirnames + filenames:
            link = Path(dirpath) / name
            if not link.is_symlink():
                continue
            target = os.readlink(link)
            if os.path.isabs(target):
                problem(f"{link}: absolute link")
            elif not any(link.resolve().is_relative_to(h) for h in homes):
                problem(f"{link}: points outside {' and '.join(h.name for h in homes)}")
            elif not link.exists():
                problem(f"{link}: dangling link")


def check_theme(theme_dir, cfg):
    cursors = theme_dir / "cursors"
    for name in dict.fromkeys(REQUIRED + list(cfg["shapes"]) + list(cfg["aliases"])):
        if not (cursors / name).exists():
            problem(f"{theme_dir.name}: no cursor {name}")
    inherits = cfg["themes"][theme_dir.name].get("inherits")
    check_links(theme_dir, theme_dir.parent / inherits if inherits else None)
    if inherits:
        check_inheriting(theme_dir, inherits)

    sizes = cfg["sizes"]
    shapes = {}
    for name, shape in cfg["shapes"].items():
        path = cursors / name
        if not path.is_file() or path.is_symlink():
            continue
        try:
            images = read_xcursor(path)
        except (ValueError, struct.error) as e:
            problem(f"{theme_dir.name}/{name}: {e}")
            continue
        want = cfg["animation"]["frames"] if "spin" in shape else 1
        for size in sizes:
            got = [i for i in images if i[0] == size]
            if len(got) != want:
                problem(f"{theme_dir.name}/{name}: {len(got)} images at size {size}, expected {want}")
            for nominal, w, h, xhot, yhot, delay, alpha in got:
                if (w, h) != (size, size):
                    problem(f"{theme_dir.name}/{name}: {w}x{h} image at size {size}")
                elif not hotspot_on_shape(w, xhot, yhot, alpha):
                    problem(f"{theme_dir.name}/{name}: hotspot {xhot},{yhot} off the shape at size {size}")
                if want > 1 and delay == 0:
                    problem(f"{theme_dir.name}/{name}: animation frame without a delay")
        shapes[name] = images

    if not (theme_dir / "index.theme").is_file():
        problem(f"{theme_dir.name}: no index.theme")
    if not (theme_dir / "manifest.hl").is_file():
        problem(f"{theme_dir.name}: no hyprcursor manifest.hl")
    by_target = {}
    for alias, target in cfg["aliases"].items():
        by_target.setdefault(target, set()).add(alias)
    for name in cfg["shapes"]:
        hlc = theme_dir / "hyprcursors" / f"{name}.hlc"
        try:
            with zipfile.ZipFile(hlc) as z:
                meta = z.read("meta.hl").decode()
                for member in z.namelist():
                    if member.endswith(".svg") and UNSAFE_SVG.search(z.read(member).decode()):
                        problem(f"{theme_dir.name}: hyprcursor shape {name}: {member} has a DOCTYPE, "
                                "a script, embedded content or an outside reference")
        except (OSError, KeyError, zipfile.BadZipFile) as e:
            problem(f"{theme_dir.name}: hyprcursor shape {name}: {e}")
            continue
        overrides = {line.split("=", 1)[1].strip() for line in meta.splitlines()
                     if line.startswith("define_override")}
        missing = by_target.get(name, set()) - overrides
        if missing:
            problem(f"{theme_dir.name}: hyprcursor shape {name} lacks overrides {sorted(missing)}")
    check_arrow_axis(theme_dir, shapes)
    return shapes


def check_inheriting(theme_dir, inherits):
    """An inheriting theme is `inherits` under its own name, for XCursor and hyprcursor."""
    target = theme_dir.parent / inherits
    index = (theme_dir / "index.theme").read_text() if (theme_dir / "index.theme").is_file() else ""
    if f"\nInherits={inherits}\n" not in index:
        problem(f"{theme_dir.name}: index.theme does not inherit {inherits}")
    manifest_path = theme_dir / "manifest.hl"
    manifest = manifest_path.read_text() if manifest_path.is_file() else ""
    if manifest_path.is_symlink() or f"name = {theme_dir.name}" not in manifest.splitlines():
        problem(f"{theme_dir.name}: manifest.hl is not its own, named {theme_dir.name}")
    for sub in ("cursors", "hyprcursors"):
        if (theme_dir / sub).resolve() != (target / sub).resolve():
            problem(f"{theme_dir.name}/{sub}: not {inherits}/{sub}")


def check_arrow_axis(theme_dir, shapes):
    """default leans ARROW_AXIS degrees right of vertical at its largest size."""
    images = shapes.get("default")
    if not images:
        return
    nominal, w, h, xhot, yhot, delay, alpha = max(images, key=lambda i: i[0])
    got = arrow_axis(w, xhot, yhot, alpha)
    if abs(got - ARROW_AXIS) > ARROW_AXIS_TOLERANCE:
        problem(f"{theme_dir.name}/default: arrow axis {got:.1f} degrees off vertical at size {nominal}, "
                f"expected {ARROW_AXIS:g} within {ARROW_AXIS_TOLERANCE:g}")


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: tools/check-theme.py <dir>")
    out = Path(sys.argv[1])
    with open(ROOT / "cursors.json") as f:
        cfg = json.load(f)
    built = {theme: check_theme(out / theme, cfg) for theme in cfg["themes"]}

    # The schemes differ in color only: every image has the same alpha in both.
    built = {t: shapes for t, shapes in built.items() if "inherits" not in cfg["themes"][t]}
    first, *others = built
    for other in others:
        for name, images in built[first].items():
            theirs = built[other].get(name)
            if theirs is None:
                continue
            if [i[0:6] for i in images] != [i[0:6] for i in theirs]:
                problem(f"{name}: {first} and {other} differ in sizes or hotspots")
            elif any(a[6] != b[6] for a, b in zip(images, theirs)):
                problem(f"{name}: {first} and {other} differ in shape")

    for p in problems:
        print(p, file=sys.stderr)
    if problems:
        sys.exit(1)
    print(f"check-theme: {', '.join(cfg['themes'])} pass")


if __name__ == "__main__":
    main()
