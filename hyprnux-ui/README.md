---
title: "hyprnux-ui"
audience: contributor
---

# hyprnux-ui

The shared UI toolkit behind Hyprnux's graphical apps: Settings, the droplet
manager, the assistant panel and the ones still to come. It is built on
[iced](https://iced.rs) 0.14 with the Wayland backend and the wgpu renderer,
and it targets Hyprland first. Other Wayland compositors work, but without
the compositor glass.

The crate holds only visual and theme code, never domain logic. An app
describes its pages with these building blocks, and every app gets the same
look, accent, fonts, contrast and glass from the user's desktop appearance
settings, live.

## Layers

```
tokens  →  HyprnuxTheme  →  primitives  →  components
```

- **Tokens** (`tokens`): the only source of raw values. Colors and accent,
  spacing, radii, sizing, typography, motion, elevation and glass
  materials. Primitives and components never hard-code a color, radius or
  shadow; they ask the theme.
- **Theme** (`theme::HyprnuxTheme`): resolves the tokens for the current
  appearance. Dark/light, accent, roundness, higher contrast, text
  legibility, reduced transparency, reduced motion, text scale and font
  families. `apply_appearance` applies the user's `appearance.json`. The
  `appearance` module loads it through its cascade (user, then system, then
  built-in defaults) and watches it with inotify, so a change made in
  Settings reaches every open app.
- **Primitives** (`primitives`): single styled controls. Text styles,
  buttons, text fields, a multi-line `text_editor_field`, password and
  search fields, checkboxes, radios, segmented controls, chips, toggles,
  sliders, pick lists, number inputs, time fields, progress bars, spinners,
  dividers, icons and QR codes.
- **Components** (`components`): composed pieces of UI.
  - App shell: sidebar or rail, page frames, a sub-page header, action
    bars and window chrome.
  - Grouped lists: rows with a leading icon or avatar, selected and
    muted rows, `checklist_row`, and a drag-to-reorder list.
  - Surfaces: cards and sections, plus a `masonry` layout for wide
    pages.
  - Overlays: `side_sheet` (a panel that slides in from the right),
    `modal_overlay` and `modal_overlay_maybe` (the base stays in the same
    widget tree whether the dialog is open or closed), dialogs, popovers,
    menus and tooltips.
  - Data display: `avatar` and `avatar_image`, stat cards, badges,
    key/value rows and empty states.
  - `image_cropper` for a round profile photo: drag to move, wheel to
    zoom, arrow and +/- keys, and a zoom slider. Its `ImageCrop` state returns the
    pixel region to keep.
  - Forms: a color picker, an editable list, a shortcut recorder with
    keycaps, a searchable `option_picker` and a palette variant grid.

Other public modules: `icons` (the Phosphor icon font, `IconName`), `fonts`
(the whole DM Sans family and JetBrains Mono, bundled), `contrast` (a WCAG audit of the
theme's text colors), `shortcut` (Hyprland `bind` text) and `hyprland`
(compositor probes and dark/light signalling). `chrome` holds the window
state controller. The iced-free appearance model lives in the sibling
`hyprnux-appearance` crate; this crate re-exports it.

## Glass

Glass is the primary material; opaque surfaces are the fallback.

- **Window glass.** The window is transparent, and Hyprland blurs what is
  behind it. The theme then renders each surface tier (`SurfaceLevel`)
  with an opacity floor, and the `contrast` tests check that text stays
  readable on it.
- **Compositor item glass.** `components::glass_item`, `primitives::glass_pill`
  and `primitives::glass_panel` attach a small Wayland subsurface. With the
  hyprglass Hyprland plugin loaded, the compositor draws real liquid glass
  behind that piece of UI. Glass looks come from the appearance settings:
  the window takes the `apps` slot's look (or the app's own), dialogs, their
  veil and glass buttons the `small` slot's, menus one fixed material.
- **Fallback.** Without blur, or with "Reduce transparency" on, every tier
  resolves to its opaque color. `hyprland::has_compositor_blur()` decides
  which mode applies at startup.

## Using it

Load the fonts through the application builder, so they are ready before
the first frame. A glyph drawn before an asynchronous font load finishes
stays wrong for as long as it is on screen.

```rust
use hyprnux_ui::{fonts, icons};

let mut app = iced::application(App::new, App::update, App::view)
    .font(icons::PHOSPHOR_FONT_BYTES);
// The whole DM Sans family (nine weights, upright and italic) and JetBrains Mono.
for face in fonts::EMBEDDED {
    app = app.font(face);
}
app.run()
```

Look at `examples/showcase` and at the real consumers (`hyprnux-settings`,
`hyprnux-droplet/gui`) for the startup wiring: loading the appearance,
subscribing to its changes, the window-chrome controller and the composed
shell.

## Showcase

The showcase is the living documentation: one page per family of
primitives and components, with every state of each one. Run it from this
directory:

```bash
cargo run --example showcase
```

The sidebar footer switches theme, blur, glass, contrast and text legibility
live. For review and screenshots, QA flags start it in an exact state. They
are parsed before iced starts; an unknown flag prints the full usage and
exits with status 2.

```bash
cargo run --example showcase -- --page data-display --theme light --contrast
cargo run --example showcase -- --page feedback --open-modal
cargo run --example showcase -- --page inputs --page-scroll 800 --size 1400x900
```

The most useful flags:

| Flag | Effect |
|---|---|
| `--page <slug>` | Opens that page: `tokens`, `text`, `buttons`, `icons`, `inputs`, `selection`, `indicators`, `dividers`, `surfaces`, `data-display`, `layout`, `feedback`, `focus`, `fonts`, `window-chrome`, `liquid-glass`, `glass-items`, `glass-presets`, `form-controls`, `navigation`, `kitchen-sink`, `shortcuts`, `color-scheme` |
| `--theme dark\|light` | Starting theme |
| `--glass on\|off`, `--blur on\|off`, `--opaque` | Forces the glass mode, overrides the blur probe, or forces the opaque fallback |
| `--accent '#rrggbb'` | Accent color |
| `--roundness F`, `--contrast`, `--text-legibility …`, `--reduce-motion` | Accessibility and shape settings |
| `--text-scale F`, `--font <family>`, `--font-mono <family>` | Font settings |
| `--nav sidebar\|rail`, `--composition flush\|card\|panels` | Shell layout |
| `--variant N` | Picks between visual alternatives on the pages that demo more than one |
| `--size WxH`, `--page-scroll N` | Window size, and a starting scroll position for shots below the fold |
| `--open-modal`, `--open-side-sheet`, `--open-menu`, `--open-select`, `--picker-open` | Opens an overlay at startup, with no click needed |
| `--qa-close-after N` | Closes the window through its own close action after N seconds |

Every flag, with its values, is listed in `examples/showcase/cli.rs`.
`--page kitchen-sink` is a realistic composed settings page, and the quickest
visual check after a change.

## Contributing

Before a change lands:

- Run, from this directory: `cargo fmt --all -- --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test`. Each crate
  of this repository has its own `Cargo.toml` and `Cargo.lock`: run the
  same three commands in every crate the change touches.
- A change to a design token regenerates hyprnux-shell's token file in the
  same change: from the repository root,
  `cargo run --manifest-path tools/design-tokens/Cargo.toml -- <path>`
  writes it to `<path>` (without a path it prints it, to compare with the
  shell's copy). `CONTRIBUTING.md` lists the other files the shell copies.
- `cargo test` includes the contrast audit and a guard test. The contrast
  audit fails if a text color or surface change drops below the contrast
  targets. The guard test fails on a text call without an explicit font, a
  hard-coded font constant, or a weighted font built by hand instead of
  through `HyprnuxTheme::font_at_weight`.
- Add every new primitive or component to the showcase, with its states
  (disabled, selected, invalid, and so on).
- For any visual change, open the affected page with the QA flags and check
  it in dark and light, with glass and without.
- Keep the rules above: values come from tokens, and there is no domain
  logic. Public names describe the role, not the look (`section`, not
  `frosted_box`).

`CONTRIBUTING.md` holds the rules and where to start; the reasoning behind each
component is in its rustdoc and in git history.

## License

MIT or Apache-2.0, at your option: `LICENSE-MIT`, `LICENSE-APACHE`.
