#!/usr/bin/env python3
"""Fail when upstream's entry files and our `_theme.scss` list different partials.

Upstream's `sass/gtk.scss` and `sass/gtk-dark.scss` are the source of truth for which
partials make the theme and in which order. Ours (`src/gtk3/_theme.scss`) repeats that
list once; this check runs under `meson test` after a rebase (see UPSTREAM.md).
"""

import re
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
UPSTREAM = PACKAGE / "upstream/sass"
THEME = PACKAGE / "src/gtk3/_theme.scss"
USE = re.compile(r"^@use '([^']+)'(?: with .*)?;", re.M)


def uses(path):
    return USE.findall(path.read_text(encoding="utf-8"))


def main():
    light = [u for u in uses(UPSTREAM / "gtk.scss") if u != "settings"]
    dark = [u for u in uses(UPSTREAM / "gtk-dark.scss") if u != "settings"]
    ours = uses(THEME)[: len(light)]
    errors = []
    if light != dark:
        errors.append("upstream gtk.scss and gtk-dark.scss list different partials")
    if ours != light:
        errors.append(f"_theme.scss starts with {ours}\n  upstream expects {light}")
    for e in errors:
        print("error:", e, file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
