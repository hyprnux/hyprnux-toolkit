---
title: "hyprnux-palette"
audience: contributor
---

# hyprnux-palette

Computes a [Material You](https://m3.material.io/styles/color/system/overview)
color palette -- either from a wallpaper image or from a single seed color --
and writes it to a state file (`palette.json`).

## Why this exists

Hyprnux's accent color today is a single user-picked hex value. Material You
derives a whole, consistent light+dark role system (primary, secondary,
tertiary, error, surface family, outline, inverse roles, ...) from one seed
color, either picked by hand or extracted from the current wallpaper. This
binary is the one place that computation happens, so every consumer (shell,
settings, hyprnux-ui) reads the same already-resolved colors instead of each
re-implementing HCT/CAM16 color math and Wu/WSMeans/Celebi quantization.

## CLI

```
hyprnux-palette --wallpaper <PATH> [--variant <V>] [--output <PATH> | --print]
hyprnux-palette --seed '#rrggbb'   [--variant <V>] [--output <PATH> | --print]
hyprnux-palette (--wallpaper <PATH> | --seed '#rrggbb') --all-variants --print
```

- `--wallpaper <PATH>` -- seed the palette from an image. Decoded with the
  `image` crate (JPEG/PNG/WebP), downscaled to ~128x128 (as
  material-color-utilities recommends, to bound quantizer work), then
  color-quantized (Celebi: Wu -> WSMeans) and ranked (`Score`) to find the
  single best "source color".
- `--seed '#rrggbb'` -- seed the palette directly from a color (e.g. today's
  hand-picked accent color). Exactly one of `--wallpaper`/`--seed` is
  required.
- `--variant <V>` -- one of the nine Material You variants (default
  `tonalSpot`): `tonalSpot`, `vibrant`, `expressive`, `fidelity`, `content`,
  `fruitSalad`, `rainbow`, `neutral`, `monochrome`. Ignored (but still
  validated) when `--all-variants` is given.
- `--output <PATH>` -- where to write `palette.json`. Defaults to
  `$XDG_STATE_HOME/hyprnux/palette.json`, falling back to
  `$HOME/.local/state/hyprnux/palette.json` when `$XDG_STATE_HOME` is
  unset, empty or relative (the XDG spec's rule, the one every reader of
  the file follows). The directory is created if missing.
- `--print` -- write the JSON to stdout instead of a file (doesn't touch
  `--output`'s path at all).
- `--all-variants` -- compute all nine variants from the same seed
  color, in one run, instead of just `--variant`'s one. Only valid alongside
  `--print` (a one-line error, non-zero exit, otherwise) -- there's no
  matching multi-variant output file shape, only the stdout JSON below. The
  seed is computed once (one image decode + quantize, if `--wallpaper`),
  then reused for all nine `ThemeBuilder` runs -- consumers that want to let
  a user preview every variant against the current wallpaper/seed (e.g.
  `hyprnux-ui`'s `components::palette_variant_grid`) call this once
  instead of shelling out nine times.

Exit code `0` on success. Non-zero with a single line on stderr for: an
unreadable/undecodable image (a HEIC dynamic wallpaper, a corrupt file, a
missing path), a malformed `--seed`, or an unknown `--variant`. **On
failure, an existing output file is left completely untouched** -- the
palette is fully computed and serialized in memory before any file is ever
opened for writing, and the write itself is atomic (see below).

## Output: `palette.json`

```json
{
  "version": 1,
  "source": "wallpaper",
  "image": "/home/user/Pictures/wallpaper.jpg",
  "variant": "tonalSpot",
  "seed": "#4d8feb",
  "light": {
    "primary": "#3f5f90",
    "onPrimary": "#ffffff",
    "primaryContainer": "#d6e3ff",
    "onPrimaryContainer": "#001b3c",
    "...": "... every role material-colors' `Scheme` exposes ..."
  },
  "dark": { "...": "same keys" }
}
```

- `source` is `"wallpaper"` or `"seed"`, depending on which flag was used.
  `image` is the wallpaper's absolute path, or `null` when seeded directly.
- `light`/`dark` each carry **every** role `material_colors::scheme::Scheme`
  exposes (49 roles: primary/secondary/tertiary/error families including
  their `*Fixed`/`*FixedDim` variants, the full surface family, outline,
  inverse roles, background, shadow, scrim), all as lowercase `#rrggbb`
  (no alpha). Consumers in v1 only read `primary`/`primaryContainer`, but
  the file carries the full set so later consumers don't need a new CLI
  flag or file format bump to reach for another role.
- Key order is stable: it mirrors `Scheme`'s own field declaration order,
  not alphabetical or insertion-order-by-accident.
- Writes are atomic: a temp file in the same directory, fsync'd, then
  renamed over the target. A reader (e.g. an inotify watcher) never
  observes a partially-written file, and a crash mid-write never corrupts
  the previous palette.

## Output: `--all-variants --print`

```json
{
  "version": 1,
  "source": "wallpaper",
  "image": "/home/user/Pictures/wallpaper.jpg",
  "seed": "#4d8feb",
  "variants": {
    "tonalSpot": {
      "light": { "primary": "#3f5f90", "...": "... same 49 roles as above ..." },
      "dark": { "...": "..." }
    },
    "vibrant": { "light": { "...": "..." }, "dark": { "...": "..." } },
    "expressive": { "...": "..." },
    "fidelity": { "...": "..." },
    "content": { "...": "..." },
    "fruitSalad": { "...": "..." },
    "rainbow": { "...": "..." },
    "neutral": { "...": "..." },
    "monochrome": { "...": "..." }
  }
}
```

No `variant` field (there isn't a single one) and no file-write path (this
shape only ever goes to stdout, via `--print`) -- otherwise identical
conventions to the single-variant file above: same `source`/`image`/`seed`
semantics, same per-scheme 49-role shape, same declaration-order key
stability (`variants`' nine keys follow the enum's own declared order,
`tonalSpot` through `monochrome`).

## Who triggers it

This crate is the palette computation binary only. hyprnux-shell runs it
while `colorScheme.source` is `wallpaper`: when the focused monitor's
displayed wallpaper image changes, when `colorScheme.source` or
`colorScheme.variant` changes, and once at startup -- a one-shot subprocess
on a real signal, never polling, and never two runs at once. Whoever writes
`palette.json` doesn't need to know who reads it;
whoever reads it (hyprnux-ui's existing inotify-based appearance watcher, or
anything else) just needs the file to show up atomically.

## Why state, not config

`palette.json` is **computed output**, not something a person edits by hand
-- it's fully determined by the current wallpaper/seed + variant, which
already live in config (`wallpaper.imagePath`, a future
`colorScheme.variant` key). Recomputing it is cheap (sub-100ms: decode +
downscale + quantize + score + build the two schemes) and it can be deleted
and regenerated at any time with no loss of user intent. That's exactly what
`$XDG_STATE_HOME` is for, matching the existing
`/var/lib/hyprnux/droplets/state.json` precedent for
generated-not-authored data.

## Vendoring

`material-colors` 0.4.2 is vendored under `vendor/material-colors-0.4.2/`
rather than pulled from crates.io -- see that directory's `PATCH.md` for
why (single maintainer, no release since 2024-08-08) and how the dependency
is scoped (`default-features = false, features = ["std"]`, i.e. never its
`image` feature, which would pull in ~60 extra crates for AV1/TIFF/EXR
encoder support we don't need just to decode a wallpaper).

## Development

```bash
cargo build --release -p hyprnux-palette   # from hyprnux-palette/
cargo test                                  # unit tests (src/lib.rs) + CLI end-to-end tests (tests/cli.rs)
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
