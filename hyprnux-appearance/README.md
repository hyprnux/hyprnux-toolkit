---
title: Appearance model
audience: contributor
description: The model of the desktop's look (theme, accent, glass, corner radii) that apps, the desktop portal and third-party themes share, with no windowing or rendering dependency.
---

# hyprnux-appearance

The pure appearance model behind Hyprnux's desktop-wide look: the
`Appearance` struct, its `appearance.json` five-tier cascade, day/night
theme resolution, the glass data model, the accent/semantic color math plus
the Material You palette data model, the surface material model and radii,
and the dark/light scheme rule, so apps, the desktop portal and third-party
themes all compute the same look.

**This crate never depends on `iced`, never renders anything, and never
depends on a windowing/rendering stack.** It exists so tools other than
`hyprnux-ui`'s own GUI consumers — `hyprnux-desktop-sync`'s GTK
color-scheme generator, a future portal daemon, a CLI, a headless config
validator — can read/write the same `appearance.json` cascade, resolve the
same glass looks, and compute the exact same `accent`/semantic colors,
without pulling in `iced`, `wgpu`, or Wayland client bindings. `hyprnux-ui`
depends on this crate by path and re-exports everything below under its own
`appearance`/`glass`/`components`/`tokens`/`color` module paths, so its
consumers (`hyprnux-settings`, `hyprnux-droplet-gui`, `hyprnux-assistant`,
`tools/design-tokens`) reach these types through those paths.

## What the crate holds

- `appearance::Appearance` and its plain sub-types (`ThemeMode`,
  `ThemeSchedule`, `FontPrefs`/`FontSizes`, `BackgroundMode`,
  `ColorSchemeConfig`, …).
- Five small enums `Appearance` itself stores (`hyprnux-ui` re-exports them
  from its `components`/`tokens` modules): `NavStyle`, `ShellComposition`,
  `ChromeStyle`, `ChromeVisibility`, `TextLegibility`. None of their
  inherent `impl`s touch `iced` or any UI code, so they are defined whole,
  methods included.
- `appearance::cascade` — the five-tier `appearance.json` merge (new/legacy ×
  user/system, plus the embedded default), leaf-level deep merge, and the
  new-user tombstone rule.
- `appearance::daynight` — the pure sunrise/sunset + schedule evaluation
  behind `ThemeMode::System` (no libc/timerfd/subscription plumbing; that
  lives in `hyprnux-ui`).
- `glass` — the glass data model (`Material`/`Role`/`LooksConfig`) and its
  pure resolution of each slot's look, the menu and the dialog into a
  `FlatMaterial`.
- `color::Rgba` — a plain `{r, g, b, a: f32}` color type (structurally
  identical to `iced::Color`, so converting between the two is a trivial
  field copy): `hyprnux-ui`'s `appearance::parse_hex_color`/
  `format_hex_color` are thin wrappers over `Rgba::parse_hex`/`format_hex`.
- `color::accent` — the bit-for-bit port of `hyprnux-shell/services/
  Appearance.qml`'s `darken`/`withContrast`/`withContrastToward` (and their
  `0.04045`-threshold luminance/contrast helpers), operating on `Rgba`;
  `hyprnux-ui`'s `tokens::accent` wraps it.
- `color::semantic` — `SemanticColors<C = Rgba>` (every field of
  `hyprnux-ui`'s `tokens::colors::SemanticColors`), `dark()`/`light_tuned()`
  (only defined for the concrete `Rgba` — see that module's own doc for why
  a fully-generic-over-`C` constructor isn't possible across a crate
  boundary), the generic `resolve()`/`map()`, and
  `SemanticColors::resolve_for` — the pure form of `hyprnux-ui`'s
  `theme::HyprnuxTheme::resolve_colors`, the one function a non-`iced` tool
  should call to reproduce every `hyprnux-ui` app's colors exactly.
- `appearance::palette` — the Material You palette data model and parsing
  (`Palette<C = Rgba>`, `SchemeRoles<C>`, `PaletteSource`,
  `PalettePreviews<C>`, `palette_path`, `load_palette`/`load_palette_from`,
  `parse_all_variants_json`). None of it needs `iced`: the color type of its
  fields is generic, and `hyprnux-ui` instantiates it with `iced::Color`.
- `glass::looks`: the glass model users see. A look is one material; a
  `default` look (`glass.default`) is what the `apps`, `shell` and `small`
  slots inherit, and each slot can take a look of its own (`Slot`, `Look`,
  `LooksConfig`, `resolve_look`, `resolve_look_name`). Menus keep one
  fixed material (`menu_material`). `migrate_glass_json` turns a
  preset-model `"glass"` section into a looks one, and `LooksConfig` reads
  either. `cascade::load` fills `Appearance::glass_looks` with it, from the
  `glass` key. `Role` names what a glass surface is.
- `surface`: the surface material model. `SurfaceTier` with its glass alpha
  per preset and its opaque floor, `Material::resolve`, `glass_tint`,
  `tier_alpha`/`tier_tint`, and `SolidBackground` (a "Solid color"
  background: its color steps each tier and its alpha replaces theirs).
  `radii::Radii` (with `scaled(roundness)`) sits beside it.
  `hyprnux-desktop-sync` builds its values contract (`ThemeValues`) from
  these, so GTK apps, and the Qt apps that follow them, get the exact
  surfaces every app renders.
- `appearance::scheme`: which scheme (dark or light) Hyprnux renders
  in right now. The appearance's `theme`, through the day/night schedule
  when it is `System`, then the background, since an opaque enough "Solid
  color" picks the scheme its text reads on (`BackgroundMode::scheme`).
  - `effective_scheme(appearance, now)` is the whole chain at an instant,
    for a process that reads `appearance.json` itself (the portal). It
    returns `EffectiveScheme { dark, next_transition_unix }`.
  - `requested_dark` and `resolve_scheme` are its pure steps; `hyprnux-ui`
    runs them apart, since its day/night answer comes from its own
    subscription.
  - `inputs()` lists every file whose change can change the answer: the
    four cascade tiers, the wallpaper palette and `/etc/localtime`. A
    long-running consumer watches their parent directories (inotify) and
    re-evaluates at `next_transition_unix` (a `CLOCK_REALTIME` timer, never
    a polling loop).
  - `evaluate_daynight` re-reads the timezone first, so a timezone change
    reaches a long-running process.
  - `current_instant()` honors `HYPRNUX_DAYNIGHT_NOW` (QA only, never set by
    a shipped app).
- `SemanticColors::for_appearance(appearance, dark, palette)` and
  `ResolveInputs::from_appearance`: `resolve_for` with the inputs
  an appearance gives (text legibility, the `accentColor` override, and
  the wallpaper palette when the color scheme follows the wallpaper). It is
  the one place a process that reads `appearance.json` itself (the portal,
  `hyprnux-desktop-sync`) turns it into colors, so the two can't drift.
  `hyprnux-ui` keeps each input as theme state (its QA flags override them
  one by one) and calls `resolve_for` directly.
- Palette reading:
  - `palette_source_path()` is the file the palette is read from:
    `palette_path()`, or `HYPRNUX_PALETTE_FILE` when set (QA, the
    showcase's `--palette-file`). Watchers watch this path, so a QA
    fixture's changes are seen too.
  - `load_palette()` is lenient: a missing file and a broken one both give
    `None`, and the accent falls back to `accentColor`.
  - `read_palette()` is strict: `Ok(None)` when there is no palette file,
    `Err(PaletteError::{Unreadable, NotJson, BadShape})` when there is one
    that can't be used. A long-running consumer uses it to keep its last
    good palette through a half-written file instead of flipping the
    accent.

## What `hyprnux-ui` keeps

Anything that returns an `iced` type, drives a live subscription, or shells
out to another GUI binary: `appearance::watch` (the inotify-driven
`iced::Subscription` over the cascade), `appearance::system_theme` (the
day/night `iced::Subscription`, built on this crate's own
`appearance::daynight`), and `appearance::palette`'s `PreviewSource`/
`load_previews`/subprocess runner (only reached through an `iced::Task`).
`tokens::accent`/`appearance::parse_hex_color`/`format_hex_color` also live
there, as thin `iced::Color` in/out wrappers around this crate's own
`color::Rgba`/`color::accent`.

## `AppearanceModel`'s `Palette` type parameter

The struct backing `Appearance` is actually `AppearanceModel<Palette = ()>`,
generic over its `palette` field's type (that type *parameter* is named
`Palette`, not to be confused with `appearance::palette::Palette<C>` below —
different generic, same word, see that module's own doc). `Appearance`
itself is a plain alias for `AppearanceModel<()>` ("no palette"), used
throughout this crate's own code; `hyprnux-ui` names its own concrete alias
as `hyprnux_appearance::appearance::AppearanceModel<palette::Palette>` (its
own `palette::Palette`, itself `appearance::palette::Palette<iced::
Color>`) and uses `AppearanceModel::with_palette` to fill
that slot in after calling this crate's `cascade::load` (which always
returns `palette: None`).

## Layout

```
src/
  lib.rs
  appearance.rs           Appearance, FontPrefs/FontSizes, ThemeMode,
                           ThemeSchedule, BackgroundMode, ColorSchemeConfig,
                           NavStyle/ShellComposition/ChromeStyle/
                           ChromeVisibility/TextLegibility, state file helpers
  appearance/
    cascade.rs             five-tier appearance.json merge
    daynight.rs             pure sunrise/sunset + schedule evaluation
    default.json            embedded default tier
    palette.rs              Palette<C>/SchemeRoles<C>/PaletteSource/
                             PalettePreviews<C>, palette.json parsing,
                             read_palette/PaletteError
    scheme.rs               effective dark/light scheme, its inputs
  glass/
    mod.rs, material.rs, flat.rs, layer_defaults.rs
    builtins.json           the preset model's presets and materials, read by
                             the migration
    looks/mod.rs            looks, slots, the fixed menu and dialog, their resolution
    looks/migrate.rs        preset-model section -> looks section
    looks/preset_model.rs   reads a preset-model section for the migration
    looks.json              built-in looks, the menu and dialog materials
  color.rs                  Rgba, parse_hex/format_hex
  color/
    accent.rs               darken/with_contrast/with_contrast_toward
    semantic.rs              SemanticColors<C>, resolve_for, for_appearance
  surface.rs                surface tiers, glass tint, opaque floors, solid
                             color background
  radii.rs                  Radii, scaled(roundness)
docs/
  daynight-vectors.json     shared with hyprnux-shell's JS port
  glass-looks-vectors.json  looks resolution per slot, and the menu (shared
                             with hyprnux-shell's GlassLooks.mjs)
  glass-migration-vectors.json
                             preset-model sections and what they migrate to
                             (shared with hyprnux-shell's GlassLooks.mjs)
  glass-looks-reference.json
                             the built-in looks, menu and dialog resolved
                             over 31 fields, held fixed by a test
  accent-vectors.json       shared with hyprnux-shell's ContrastMath.js/
                             PaletteLogic.js (byte-identical)
  accent-vectors.py         generates accent-vectors.json
  solid-scheme-vectors.json the "Solid color" scheme rule, shared with the
                             shell; solid-scheme-vectors.py generates it
```

`appearance-merge-vectors.json` lives in the sibling `hyprnux-ui/docs/`
folder of this repository, not in this crate's `docs/`: other programs read
it from there, so this crate's cascade test reads that one copy instead of
duplicating it.
