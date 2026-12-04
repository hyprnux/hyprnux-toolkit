#!/usr/bin/env python3
"""Write the built-in default values of the GTK theme and the Qt style.

The values come from the runtime generator, so the defaults are exactly what the
apps render: `hyprnux-desktop-sync --theme-values` is fed the shipped-defaults
request (empty appearance, no palette) and its JSON is written, in a fixed key
order, to both packages (see docs/third-party-theming.md).

    sync-defaults.py                    write both files
    sync-defaults.py --check            exit 1 if either file is stale
    sync-defaults.py --generator PATH   use this hyprnux-desktop-sync binary

Without --generator the script builds the generator, its sibling package
hyprnux-desktop-sync, with `cargo build --release --manifest-path <its Cargo.toml>`
into $CARGO_TARGET_DIR when set, else into this package's ignored target/ (never
into hyprnux-desktop-sync's own target/, which a dev desktop may be running).
"""

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

# The folder of this package and its siblings: the root of this repository,
# where the crates and packages sit side by side.
# hyprnux-inputs: packages/hyprnux-desktop-sync packages/hyprnux-qt-style/src/defaults.json
SIBLINGS = Path(__file__).resolve().parents[2]
MANIFEST = SIBLINGS / "hyprnux-desktop-sync/Cargo.toml"
TARGET_DIR = Path(
    os.environ.get("CARGO_TARGET_DIR")
    or SIBLINGS / "hyprnux-gtk-theme/target/desktop-sync"
)
OUTPUTS = [
    SIBLINGS / "hyprnux-gtk-theme/values/defaults.json",
    SIBLINGS / "hyprnux-qt-style/src/defaults.json",
]

# The shipped defaults: no appearance overrides, no palette. The defaults ship
# with no forced mode and no per-app exceptions.
REQUEST = {"appearance": {}, "palette": None}

KEYS = [
    "accent", "accentStrong", "accentGlyphFill", "accentContainer", "onAccent",
    "textPrimary", "textSecondary", "textTertiary", "textDisabled",
    "borderSubtle", "borderEmphasis", "borderFocus",
    "hover", "pressed", "toggleOff",
    "success", "warning", "danger",
    "surfaceBase", "surfaceThin", "surfaceRegular", "surfaceThick",
    "surfacePopup",
    "chromeClose", "chromeFloat", "chromeFullscreen", "chromeIdle",
    "controlsIdle", "controlsHandle",
]


def generator_binary(explicit):
    if explicit:
        return Path(explicit)
    env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET_DIR))
    subprocess.run(
        ["cargo", "build", "--release", "--manifest-path", str(MANIFEST)],
        check=True, env=env, stdout=sys.stderr,
    )
    return TARGET_DIR / "release/hyprnux-desktop-sync"


def build(binary):
    out = subprocess.run(
        [str(binary), "--theme-values"],
        input=json.dumps(REQUEST), text=True, check=True, capture_output=True,
    ).stdout
    src = json.loads(out)
    missing = [k for k in ("version", "glass", "reduceMotion", "secondaryButton", "windowTitle", "radii", "colors",
                          "raisedButton")
               if k not in src]
    if missing:
        sys.exit("generator output lacks %s" % ", ".join(missing))
    colors = {}
    for mode in ("dark", "light"):
        values = src["colors"][mode]
        missing = [k for k in KEYS if k not in values]
        if missing:
            sys.exit("generator output lacks %s.%s" % (mode, ", ".join(missing)))
        colors[mode] = {k: values[k].upper() for k in KEYS}
    doc = {
        "version": src["version"],
        "glass": src["glass"],
        "reduceMotion": src["reduceMotion"],
        "secondaryButton": src["secondaryButton"],
        "windowTitle": src["windowTitle"],
        "mode": None,
        "exceptions": [],
        "radii": {k: int(src["radii"][k]) for k in ("small", "medium", "large")},
        "colors": colors,
        "raisedButton": {mode: src["raisedButton"][mode] for mode in ("dark", "light")},
    }
    return json.dumps(doc, indent=2) + "\n"


def main():
    ap = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--generator", metavar="PATH")
    args = ap.parse_args()
    text = build(generator_binary(args.generator))
    if args.check:
        stale = [p for p in OUTPUTS if not p.exists() or p.read_text() != text]
        for p in stale:
            print("stale: %s" % p.relative_to(SIBLINGS), file=sys.stderr)
        return 1 if stale else 0
    for p in OUTPUTS:
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
        print("wrote %s" % p.relative_to(SIBLINGS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
