---
title: "hyprnux-cursors"
audience: contributor
---

# hyprnux-cursors

The Hyprnux cursor themes, in two colors plus a name that follows the mode:

- `Hyprnux-Black` is a dark cursor with a light outline.
- `Hyprnux-White` is a light cursor with a dark outline.
- `Hyprnux` follows the mode: hyprnux-desktop-sync and the shell set `Hyprnux-White` in
  dark mode and `Hyprnux-Black` in light mode. On its own, it is `Hyprnux-Black`.

Each one ships in two formats:

- XCursor (`cursors/`) at 16 to 96 px, for every toolkit and XWayland.
- hyprcursor (`manifest.hl`, `hyprcursors/`), for the cursor Hyprland draws itself. It
  uses vector shapes, so it stays sharp at fractional scales.

Pick a theme in Settings › Appearance › Cursor.

## Sources

| Path | What |
|---|---|
| `svg/shapes/<shape>.svg` | one shape on a 24 grid, in the dark scheme |
| `svg/sized/<shape>@<N>.svg` | a thin-line shape (crosshair, context menu) snapped to the N px grid |
| `cursors.json` | colors, themes, sizes, animation, every shape's hotspot and the alias names |

A theme with `inherits` draws nothing: its folder links to that theme's `cursors/` and
`hyprcursors/`, with its own `index.theme` (`Inherits=`) and `manifest.hl`, since hyprcursor
finds a theme by its manifest name.

The light scheme is the dark one with the fill and outline colors swapped. Pointer, grab
and grabbing keep the logo colors in both schemes.

A hotspot is a pixel on the 24 grid. At size N it becomes `round(N · h / 24)`, the same
rounding as hyprcursor.

In `wait` and `progress`, the elements with `class="spin"` turn around the shape's
`spin` point. The animation has `animation.frames` steps of `animation.delay_ms` each.

The elements with `class="arrow"` (the drop of default, right_ptr, the badge shapes and
no-drop) are turned by `arrow.tilt` degrees and scaled by `arrow.scale` around
`arrow.pivot`, the tip, so the hotspot stays on it. The build stops when a drawing has
`class="arrow"` elements and its shape has no `arrow` key, or the reverse.

To add a shape:

1. Draw `svg/shapes/<name>.svg` using the two scheme colors.
2. Give it a `hotspot` in `cursors.json`.
3. Point its other names at it under `aliases`.

## Build and check

```bash
tools/build-theme.py <out-dir>    # needs rsvg-convert, hyprcursor-util, Pillow
tools/check-theme.py <out-dir>
HYPRNUX_PACKAGES_DIR=/path/to/hyprnux-packages tests/run-tests.sh  # throwaway container: makepkg, pacman -U, libXcursor and libhyprcursor loads, installed files
```

`tests/run-tests.sh` needs Docker, network access and a checkout of
hyprnux-packages, which holds the recipe (`PKGBUILD`); without
`HYPRNUX_PACKAGES_DIR` it is skipped.

The package is built by Hyprnux's packaging tooling from an exported folder
(not part of this repository), from the last commit, never in a checkout.
The recipe (`PKGBUILD`) is in the hyprnux-packages repository.

`check-theme.py` fails when:

- a cursor name that toolkits ask for is missing;
- a link is absolute or leaves its theme (an inheriting theme may link into the theme it
  inherits, and only there);
- an inheriting theme lacks `Inherits=` or its own `manifest.hl`;
- a size or an animation frame is missing;
- a hotspot misses its shape at some size;
- the main arrow leans more than 2 degrees away from the classic 22.5 degrees off vertical;
- the two schemes differ in anything but color;
- a hyprcursor shape lacks one of its alias names;
- a shipped SVG has a DOCTYPE, an entity, a script, embedded content or a reference
  outside its own file (Hyprland renders these SVGs inside the compositor).

## Known limits

- Below 24 px the 24 grid is scaled down. Shapes keep their outline, but small badges
  (help, menu) blur.
- The animation ring uses the default accent `#4D8FEB`, not the accent the user chose.
- When the mode changes, an XWayland app keeps the previous `Hyprnux` color until it
  restarts.
