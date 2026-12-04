#!/usr/bin/env python3
"""Builds the Hyprnux cursor themes from svg/ and cursors.json.

    tools/build-theme.py <out-dir>

Writes one folder per theme in <out-dir> (Hyprnux-Black, Hyprnux-White), each with
index.theme, cursors/ (XCursor files plus relative alias links) and the hyprcursor
theme (manifest.hl, hyprcursors/). Needs rsvg-convert (librsvg), hyprcursor-util
(hyprcursor) and Pillow. <out-dir> must not hold the themes already.

Sources are drawn on a 24 grid in the dark scheme; the light scheme swaps the fill
and outline colors. A shape with "sized" sources uses svg/sized/<shape>@<N>.svg at
those sizes (thin lines snapped to that pixel grid). A shape with "spin" turns its
class="spin" elements around that point, one frame per step. A shape with "arrow": true
turns its class="arrow" elements by the shared "arrow" tilt (and scale) around the arrow's
tip.

A theme with "inherits" draws nothing: its folder links to that theme's cursors and
hyprcursor shapes, with its own name (Hyprnux, the name that follows the mode).
"""

import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
GRID = 24
XCURSOR_IMAGE = 0xFFFD0002


def load_config():
    with open(ROOT / "cursors.json") as f:
        return json.load(f)


def hotspot_at(h, size):
    """The hotspot pixel at `size`, rounded like hyprcursor (round(size * h / 24))."""
    return min(size - 1, int(size * h / GRID + 0.5))


def scheme(svg, colors, swap):
    if not swap:
        return svg
    a, b = colors["fill"], colors["outline"]
    pattern = re.compile(f"({re.escape(a)}|{re.escape(b)})", re.IGNORECASE)
    return pattern.sub(lambda m: b if m.group(0).upper() == a.upper() else a, svg)


TAG = re.compile(r"<[a-zA-Z][^<>]*>")


def transformed(svg, cls, transform, what):
    """`svg` with `transform` applied outside every element that has class `cls`, after
    any transform the element already carries. Exits when no element has the class."""
    count = 0

    def one(m):
        nonlocal count
        tag = m.group(0)
        c = re.search(r'\sclass="([^"]*)"', tag)
        if not c or cls not in c.group(1).split():
            return tag
        count += 1
        t = re.search(r'\stransform="([^"]*)"', tag)
        if t:
            return tag.replace(t.group(0), f' transform="{transform} {t.group(1)}"', 1)
        return tag.replace(c.group(0), f'{c.group(0)} transform="{transform}"', 1)

    out = TAG.sub(one, svg)
    if count == 0:
        sys.exit(f"build-theme: {what} has no class=\"{cls}\" element")
    return out


def spun(svg, center, angle):
    """`svg` with every class="spin" element turned by `angle` degrees around `center`."""
    if angle == 0:
        return svg
    cx, cy = center
    return transformed(svg, "spin", f"rotate({angle:g} {cx:g} {cy:g})", "a spinning shape")


def tilted(svg, arrow, name):
    """`svg` with every class="arrow" element turned by arrow["tilt"] degrees (clockwise) and
    scaled by arrow.get("scale", 1) around arrow["pivot"], the tip of the arrow. Nothing but
    those elements moves: the badge, the ring and the shadow filter stay where they are."""
    cx, cy = arrow["pivot"]
    tilt, scale = arrow["tilt"], arrow.get("scale", 1)
    t = f"translate({cx:g} {cy:g}) rotate({tilt:g})"
    if scale != 1:
        t += f" scale({scale:g})"
    return transformed(svg, "arrow", f"{t} translate({-cx:g} {-cy:g})", f"{name} (an arrow shape)")


def frames(name, shape, cfg, svg):
    """The shape's frames as SVG texts: one, or `frames` turned copies."""
    if "spin" not in shape:
        return [svg]
    count = cfg["animation"]["frames"]
    return [spun(svg, shape["spin"], 360 * k / count) for k in range(count)]


def source(name, shape, size, cfg):
    """The shape's SVG at `size`, with the arrow tilt applied."""
    sized = ROOT / "svg" / "sized" / f"{name}@{size}.svg"
    if size in shape.get("sized", []):
        svg = sized.read_text()
    else:
        svg = (ROOT / "svg" / "shapes" / f"{name}.svg").read_text()
    arrow = shape.get("arrow")
    if arrow is not None and arrow is not True:
        sys.exit(f"build-theme: {name} has \"arrow\": {arrow!r}, only true is allowed")
    if arrow is None:
        # A drawn arrow with no "arrow" key would ship upright (tilted() refuses the reverse).
        if re.search(r'\sclass="[^"]*\barrow\b', svg):
            sys.exit(f"build-theme: {name} has class=\"arrow\" elements but no \"arrow\" key in cursors.json")
        return svg
    return tilted(svg, cfg["arrow"], name)


def render(svg, size):
    png = subprocess.run(
        ["rsvg-convert", "--width", str(size), "--height", str(size), "--format", "png"],
        input=svg.encode(), capture_output=True, check=True,
    ).stdout
    img = Image.open(io.BytesIO(png)).convert("RGBA")
    if img.size != (size, size):
        sys.exit(f"build-theme: rendered {img.size} for size {size}")
    return img


def argb_premultiplied(img):
    """XCursor pixels: premultiplied ARGB, little endian, row by row."""
    raw, out = img.tobytes(), bytearray()
    for i in range(0, len(raw), 4):
        r, g, b, a = raw[i:i + 4]
        out += struct.pack("<I", (a << 24) | ((r * a + 127) // 255) << 16 | ((g * a + 127) // 255) << 8 | ((b * a + 127) // 255))
    return bytes(out)


def xcursor(images):
    """An XCursor file from [(size, xhot, yhot, delay_ms, Image)], in that order."""
    header = struct.pack("<4sIII", b"Xcur", 16, 0x10000, len(images))
    toc, chunks = b"", b""
    pos = 16 + 12 * len(images)
    for size, xhot, yhot, delay, img in images:
        chunk = struct.pack("<IIIIIIIII", 36, XCURSOR_IMAGE, size, 1, size, size, xhot, yhot, delay)
        chunk += argb_premultiplied(img)
        toc += struct.pack("<III", XCURSOR_IMAGE, size, pos)
        chunks += chunk
        pos += len(chunk)
    return header + toc + chunks


def build_xcursor(name, shape, cfg, swap, cursors_dir):
    delay = cfg["animation"]["delay_ms"] if "spin" in shape else 0
    hx, hy = shape["hotspot"]
    images = []
    for size in cfg["sizes"]:
        svg = scheme(source(name, shape, size, cfg), cfg["colors"], swap)
        for frame in frames(name, shape, cfg, svg):
            images.append((size, hotspot_at(hx, size), hotspot_at(hy, size), delay, render(frame, size)))
    (cursors_dir / name).write_bytes(xcursor(images))


def stage_hyprcursor(name, shape, cfg, swap, aliases, stage_dir):
    """One hyprcursor shape folder: SVG frames, or PNGs at every size for a sized shape
    (hyprcursor scales an SVG freely, which would blur the snapped lines)."""
    d = stage_dir / name
    d.mkdir(parents=True)
    hx, hy = shape["hotspot"]
    meta = [
        "resize_algorithm = none" if "sized" in shape else "resize_algorithm = bilinear",
        f"hotspot_x = {hx / GRID:.6f}",
        f"hotspot_y = {hy / GRID:.6f}",
    ]
    meta += [f"define_override = {a}" for a in sorted(aliases)]
    delay = f", {cfg['animation']['delay_ms']}" if "spin" in shape else ""
    if "sized" in shape:
        for size in cfg["sizes"]:
            svg = scheme(source(name, shape, size, cfg), cfg["colors"], swap)
            render(svg, size).save(d / f"{name}-{size}.png")
            meta.append(f"define_size = {size}, {name}-{size}.png")
    else:
        svg = scheme(source(name, shape, GRID, cfg), cfg["colors"], swap)
        for k, frame in enumerate(frames(name, shape, cfg, svg)):
            (d / f"{name}-{k:02d}.svg").write_text(frame)
            meta.append(f"define_size = 0, {name}-{k:02d}.svg{delay}")
    (d / "meta.hl").write_text("\n".join(meta) + "\n")


def build_theme(theme, spec, cfg, out_dir, work_dir):
    tdir = out_dir / theme
    cursors_dir = tdir / "cursors"
    cursors_dir.mkdir(parents=True)
    swap = spec["swap"]
    shapes = cfg["shapes"]

    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        for job in [pool.submit(build_xcursor, n, s, cfg, swap, cursors_dir) for n, s in shapes.items()]:
            job.result()

    for alias, target in cfg["aliases"].items():
        os.symlink(target, cursors_dir / alias)

    (tdir / "index.theme").write_text(
        "[Icon Theme]\n"
        f"Name={spec['name']}\n"
        f"Name[fr]={spec['name_fr']}\n"
        f"Comment={spec['comment']}\n"
    )

    # hyprcursor: staged in work_dir, packed by hyprcursor-util, moved into the theme.
    stage = work_dir / theme
    by_target = {}
    for alias, target in cfg["aliases"].items():
        by_target.setdefault(target, []).append(alias)
    for name, shape in shapes.items():
        stage_hyprcursor(name, shape, cfg, swap, by_target.get(name, []), stage / "hyprcursors")
    (stage / "manifest.hl").write_text(
        f"name = {theme}\n"
        f"description = {spec['comment']}\n"
        "version = 1\n"
        "cursors_directory = hyprcursors\n"
    )
    packed = work_dir / "packed"
    packed.mkdir(exist_ok=True)
    subprocess.run(["hyprcursor-util", "--create", str(stage), "--output", str(packed)],
                   check=True, stdout=subprocess.DEVNULL)
    result = packed / f"theme_{theme}"
    shutil.move(result / "manifest.hl", tdir / "manifest.hl")
    shutil.move(result / "hyprcursors", tdir / "hyprcursors")


def build_inheriting_theme(theme, spec, out_dir):
    """A theme folder that is another theme under its own name: index.theme with Inherits,
    relative links to the other theme's cursors/ and hyprcursors/, and its own manifest.hl
    (hyprcursor finds a theme by its manifest name or its folder name)."""
    target = spec["inherits"]
    tdir = out_dir / theme
    tdir.mkdir()
    for sub in ("cursors", "hyprcursors"):
        # hyprnux-inputs: -- these ../ are links it makes inside the themes it writes, not reads
        os.symlink(f"../{target}/{sub}", tdir / sub)
    (tdir / "index.theme").write_text(
        "[Icon Theme]\n"
        f"Name={spec['name']}\n"
        f"Name[fr]={spec['name_fr']}\n"
        f"Comment={spec['comment']}\n"
        f"Inherits={target}\n"
    )
    (tdir / "manifest.hl").write_text(
        f"name = {theme}\n"
        f"description = {spec['comment']}\n"
        "version = 1\n"
        "cursors_directory = hyprcursors\n"
    )


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: tools/build-theme.py <out-dir>")
    out_dir = Path(sys.argv[1]).resolve()
    cfg = load_config()
    for theme in cfg["themes"]:
        if (out_dir / theme).exists():
            sys.exit(f"build-theme: {out_dir / theme} already exists")
    work_dir = out_dir / ".build-theme"
    shutil.rmtree(work_dir, ignore_errors=True)
    work_dir.mkdir(parents=True)
    for theme, spec in cfg["themes"].items():
        if "inherits" not in spec:
            build_theme(theme, spec, cfg, out_dir, work_dir)
            print(f"build-theme: {theme}")
    for theme, spec in cfg["themes"].items():
        if "inherits" in spec:
            target = cfg["themes"].get(spec["inherits"])
            if target is None or "inherits" in target:
                sys.exit(f"build-theme: {theme} inherits {spec['inherits']}, not a drawn theme")
            build_inheriting_theme(theme, spec, out_dir)
            print(f"build-theme: {theme} (inherits {spec['inherits']})")
    shutil.rmtree(work_dir)


if __name__ == "__main__":
    main()
