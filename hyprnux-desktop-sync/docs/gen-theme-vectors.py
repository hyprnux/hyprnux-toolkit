#!/usr/bin/env python3
"""Rebuild docs/theme-values-vectors/: the cross-check of the values
contract against the Python reference tools.

For each case below this writes, inside `theme-values-vectors/<case>/`:

    request.json                  the stdin request (`appearance`, `palette`)
    values.json                   this crate's `--theme-values` output
    gtk-3.0/hyprnux.css           write-values.py (GTK theme package)
    gtk-4.0/hyprnux.css           write-values.py

`src/lib.rs`'s `theme_value_vectors` test resolves every `request.json` and
asserts this crate's output equals these files (values.json byte-identical,
the CSS after its first line). No KDE file is generated or checked
(Qt apps follow the GTK settings under gtk3). Nothing outside this
folder is written.

Run from anywhere, whenever a case or the reference tools change:
    python3 hyprnux-desktop-sync/docs/gen-theme-vectors.py
Use CARGO_TARGET_DIR to keep the build out of the crate's own target/.
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

CRATE = Path(__file__).resolve().parents[1]
# hyprnux-inputs: packages/hyprnux-gtk-theme/tools/write-values.py
PACKAGES = CRATE.parent
VECTORS = Path(__file__).resolve().parent / "theme-values-vectors"
WRITE_VALUES = PACKAGES / "hyprnux-gtk-theme/tools/write-values.py"

CASES = {
    "default": {},
    "pastel-accent": {"accentColor": "#F4B6C2"},
    "roundness-half": {"roundness": 0.5},
    "glass-off": {"reduceTransparency": True},
    "solid-color": {"background": {"mode": "custom", "color": "#2A3F5F", "alpha": 0.9}},
    "reduce-motion": {"reduceMotion": True},
    "secondary-raised": {"secondaryButtonStyle": "raised"},
    "secondary-glass": {"secondaryButtonStyle": "glass"},
    "window-title": {"showWindowTitle": True},
}


def run(cmd, **kwargs):
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    return subprocess.run(cmd, check=True, env=env, **kwargs)


def main():
    if VECTORS.exists():
        shutil.rmtree(VECTORS)
    for name, appearance in CASES.items():
        case = VECTORS / name
        case.mkdir(parents=True)
        request = {"appearance": appearance, "palette": None}
        (case / "request.json").write_text(json.dumps(request, indent=2) + "\n", encoding="utf-8")
        values = run(
            ["cargo", "run", "-q", "--bin", "hyprnux-desktop-sync", "--", "--theme-values"],
            cwd=CRATE,
            input=(case / "request.json").read_bytes(),
            stdout=subprocess.PIPE,
        ).stdout
        (case / "values.json").write_bytes(values)
        run([sys.executable, str(WRITE_VALUES), str(case / "values.json"), str(case)])
        print("wrote", case.relative_to(CRATE))


if __name__ == "__main__":
    main()
