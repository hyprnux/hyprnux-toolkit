---
title: "`appearance.json` schema"
---

# `appearance.json` schema

Desktop-wide appearance preferences, shared by the programs in
[Readers and writers](#readers-and-writers): accent color and desktop appearance
are a **Hyprnux** setting under `~/.config/hyprnux/`, not a `hyprnux-shell`
one. This document describes the on-disk shape and the cascade that resolves
it; the Rust side lives in `hyprnux-appearance/src/appearance.rs`
(the [`Appearance`] struct) and
`hyprnux-appearance/src/appearance/cascade.rs` (the merge itself),
a crate of its own so a non-`iced` tool can use the same model;
`hyprnux-ui` re-exports both under its own `appearance`/`appearance::cascade`
paths.

## Readers and writers

| Program | Role |
|---|---|
| `hyprnux-shell` (QML) | Reads the same five-tier cascade (`services/config/AppearanceCascade.qml`, behind `DesktopAppearance`), checked against the shared merge vectors. Writes the new user tier through `DesktopAppearance.set()`: one dotted key per call; a debounced flush re-reads the file and writes only the pending keys, atomically. |
| `hyprnux-ui` (this crate) | Reads the full five-tier cascade below via `appearance::cascade::load()`. **Never writes the new user tier** — see [Writers](#writers). |
| `hyprnux-settings` | Reads the cascade (`cascade::effective_value()`) and writes the new user tier through its appearance store (`cascade::set_user_value`/`remove_user_value`); writes the new system tier through its elevated writer (see [System tier edits](#system-tier-edits)). |
| `hyprnux-desktop-sync` | Turns the effective appearance into the settings other toolkits read — fonts, dark/light, icon and cursor themes, window shape and colors: GTK (`gsettings`, `settings.ini`, `hyprnux.css`), Qt (the GTK settings above, which Qt reads under `QT_QPA_PLATFORMTHEME=gtk3`, and the Qt style's values file), Zen Browser's accent and Hyprland's `desktop.lua`. `hyprnux-shell` applies its ops for the user (`gsettings set`, INI key merges, file writes); `hyprnux-settings` applies its `render_system` plan to `/etc`. Its on/off switches are the shell config's `desktopSync.enabled`/`desktopSync.targets.*`, not keys of this file. |
| `hyprnux-gtk-appmenu` (C, GTK3 module) | Reads one key, `showAppMenus`, with its own copy of the five-tier rule (`src/hyprnux-gtk-appmenu.c`, `resolve_show_app_menus()`), and follows the files with inotify. Never writes. |
| `xdg-desktop-portal-hyprnux` | Reads the cascade through `hyprnux-appearance` (`cascade::load()` in `src/resolve.rs`) and publishes the color scheme, accent, contrast and reduced-motion preferences under `org.freedesktop.appearance`. Never writes. |

## Keys

All keys are top-level (flat camelCase) in `appearance.json` — no nesting
beyond `background` (an object) and `fontSizes` (an object). This mirrors
the legacy `designSystem` object's own flatness; the only structural
difference from the legacy shape is that these keys are not wrapped in a
`designSystem` object at all, and three keys come from a sibling
`appearance` object (see the name-mapping table below).

| Key | Type | Default | Range / values | Readers |
|---|---|---|---|---|
| `theme` | `"dark" \| "light" \| "system"` | `"system"` | — | shell, hyprnux-ui, Settings |
| `themeSchedule` | object — see [Theme schedule](#theme-schedule) below | `{mode: "daynight", location: "auto", customStart: "19:00", customEnd: "07:00"}` (`lat`/`lon` absent) | read only when `theme == "system"` | hyprnux-ui (`appearance::daynight`), shell (`services/theme/DayNight.js`, through `SystemTheme`) |
| `background` | object, `{mode: "liquidPreset", preset: "transparent"\|"clear"\|"regular"\|"frosted"}` or `{mode: "custom", color: "#rrggbb", alpha}` | `{mode: "liquidPreset", preset: "regular", alpha: 1.0}` | A `custom` color at `alpha >= 0.5` decides the light/dark scheme the text renders in: relative luminance below `0.179129` (where white and black text tie on WCAG contrast) renders dark, above it light, whatever `theme` asks; below `0.5`, or with no parsable `color`, `theme` stands (`hyprnux_appearance::appearance::solid_color_scheme`, which the shell mirrors; shared vectors in `hyprnux-appearance/docs/solid-scheme-vectors.json`). `"transparent"` draws no tint at all, at every tier (the shell also turns the compositor blur off); reduce transparency / increase contrast still force the opaque material. `alpha` clamped `0.0..=1.0`, absent = `1.0` (a solid color is solid until lowered). `color` has **no shipped default on purpose**: absent, `""` or unparsable = the theme's own glass tint, which differs between dark and light (`HyprnuxTheme::default_background_tint(dark)` returns it as `"#RRGGBB"` for a settings UI to display). `alpha` sits in the default next to `preset` so the leaf merge hands a settings UI `1.0` when the user switches to `custom`; it is ignored in `liquidPreset` mode | hyprnux-ui, shell, Settings |
| `increaseContrast` | bool | `false` | — | hyprnux-ui, Settings |
| `reduceTransparency` | bool | `false` | — | hyprnux-ui, Settings |
| `reduceMotion` | bool | `false` | — | hyprnux-ui (`HyprnuxTheme::reduce_motion`: every motion duration resolves to `0`, so transitions jump to their end state; spinners and indeterminate indicators show a static glyph, skeletons a fixed tone), Settings |
| `roundness` | f32 | `1.0` | clamp `0.0..=1.5` | hyprnux-ui, Settings |
| `windowControls` | `"auto" \| "always" \| "hidden"` | `"auto"` | when the window controls show: `auto` while the window floats | hyprnux-ui, Settings |
| `showWindowTitle` | bool | `false` | the window title of Hyprnux apps (the name at the top of their sidebar); Hyprland draws no title bar on other windows | hyprnux-ui, Settings |
| `showAppMenus` | bool | `false` | whether Hyprnux apps also show their menus (File, Edit…) in their own window; `false` (the default) shows them only in the desktop's menu bar through `org_kde_kwin_appmenu`, and they stay in the window while the compositor doesn't take it | hyprnux-ui (`app_menu`), Settings |
| `windowControlsStyle` | `"handle" \| "dots" \| "menu" \| "none"` | `"handle"` | `handle`: a thin bar that shows the dots when hovered, in the dots' own zone; `none`: no controls (the keybinds still work); any other value loads as the default | hyprnux-ui, Settings |
| `windowControlsSide` | `"left" \| "center" \| "right"` | `"center"` | where the controls sit at the window's top: a corner, or (the handle only) centered over the content; `dots`/`menu` read `center` as `right`. Close comes first in the left corner, last on the right | hyprnux-ui, Settings |
| `superKeyStyle` | `"text" \| "command" \| "hyprnux" \| "tux" \| "windowGlyph"` | `"hyprnux"` | how the SUPER key shows on a keycap: its word, or a glyph (`hyprnux-ui/assets/keys/*.svg`, 16x16, single color); every other key keeps its word; any other value loads as the default | hyprnux-ui (`components::keycaps`), shell (`KeyGlyphs`), Settings |
| `secondaryButtonStyle` | `"flat" \| "raised" \| "glass"` | `"flat"` | how a secondary button is drawn: `flat` a tinted fill with a hairline, `raised` a pill lifted by a soft shadow, `glass` a pill of the compositor's own glass (`raised` where that glass isn't available); any other value loads as the default | hyprnux-ui (`HyprnuxTheme::action_button_style`), Settings; desktop-sync for the GTK and Qt themes, where `glass` reads as `raised` |
| `navigationStyle` | `"sidebar" \| "rail"` | `"sidebar"` | — | hyprnux-ui, Settings |
| `shellComposition` | `"flush" \| "floating" \| "panels"` | `"flush"` | — | hyprnux-ui, Settings |
| `textLegibility` | `"standard" \| "enhanced" \| "maximum"` | `"standard"` | — | hyprnux-ui, Settings |
| `accentColor` | `"#rrggbb"` string | `"#4D8FEB"` | a 6-digit hex string; unparsable degrades to the current theme's own tint (not an error) | hyprnux-ui (`HyprnuxTheme::set_accent`: `accent`/`accent_strong`, same math as the shell), shell, Settings, desktop-sync |
| `colorScheme` | object — see [Color scheme (Material You)](#color-scheme-material-you) below | `{source: "accent", variant: "tonalSpot"}` | tolerant per field | hyprnux-ui (`HyprnuxTheme::resolve_colors`), `hyprnux-palette` (reads `variant`), Settings |
| `fontFamily` | string | `"DM Sans"` | a family name; empty/not installed falls back to the vendored default | hyprnux-ui (`HyprnuxTheme::fonts().text` via `set_fonts`; every render call site reads it through `theme.fonts()`/`theme.text_at_weight()` — a guard test, `tests/font_scan_guard.rs`, keeps the vendored constants from creeping back in), shell, Settings, desktop-sync |
| `fontFamilyMono` | string | `"JetBrains Mono"` | same fallback rule as `fontFamily` | hyprnux-ui (`HyprnuxTheme::fonts().mono`, same guard test as above), shell, Settings, desktop-sync |
| `fontFamilySmall` | string | `""` | `""`, or a family missing from the font database, means the resolved `fontFamily` (KDE "Small" — caption/label-sized text) | hyprnux-ui (`HyprnuxTheme::fonts().small`); shell (small text: descriptions, dates, bar items — **including the bar's window-title widget**, which stays a bar item at bar size); Settings |
| `fontFamilyMenu` | string | `""` | same fallback rule as `fontFamilySmall` (KDE "Menu" — dropdown/menu rows) | hyprnux-ui (`HyprnuxTheme::fonts().menu`); shell (menus, pop-outs); Settings |
| `fontFamilyWindowTitle` | string | `""` | same fallback rule as `fontFamilySmall` (KDE "Window title" — the in-app window-chrome title) | hyprnux-ui (`HyprnuxTheme::fonts().window_title`); Settings; desktop-sync (Hyprland `group:groupbar:font_family` through `desktop.lua`). **Not** the shell bar's window-title widget (see `fontFamilySmall`) |
| `textScale` | f32 | `1.0` | clamp `0.9..=2.0` | hyprnux-ui (`Typography::derive`), Settings, desktop-sync |
| `fontSizes.body` | f32, rounded on read | `14` | clamp `10..=24` | hyprnux-ui (`Typography::derive`), Settings, desktop-sync |
| `fontSizes.caption` | f32, rounded on read | `12` | clamp `9..=18` (KDE "Small" size) | hyprnux-ui (`Typography::derive`), shell (bar items incl. its window-title widget), Settings |
| `fontSizes.heading` | f32, rounded on read | `16` | clamp `12..=32`; anchor of the in-app title ladder (`headingSmall`/`headingLarge`/`display`) | hyprnux-ui (`Typography::derive`), Settings |
| `fontSizes.mono` | f32, rounded on read | `13` | clamp `9..=24` | hyprnux-ui (`Typography::derive`), Settings, desktop-sync |
| `fontSizes.menu` | f32, rounded on read | `14` | clamp `10..=24` (KDE "Menu" size) | hyprnux-ui (`Typography::derive`), shell (menus, pop-outs), Settings |
| `fontSizes.windowTitle` | f32, rounded on read | `16` | clamp `10..=32` (KDE "Window title" size) | hyprnux-ui (`Typography::derive`; the chrome title strip grows with it), Settings, desktop-sync (Hyprland's group bar) |
| `glass` | object, `glass::looks::LooksConfig` — `{default, slots, apps, layers, looks}`, plus `layerDefaults` (`glass::LayerDefaults`) and `usage` (`glass::GlassUsage`: `windows`, `hyprnuxApps`, `bar`, `panels`, `desktop`, booleans, each on when unset or not a boolean: where the compositor draws Hyprnux's glass) | `{"preset": "hyprnux", "apps": {}, "layers": {}, "presets": {}, "materials": {}}`, a preset-model section read as no `default`: every area keeps its own Hyprnux look | a look name per level (default, area, app, layer); see [Glass looks](#glass-looks) below | hyprnux-ui (`glass::looks`, through `Appearance::glass_looks`), Settings, the shell's `glass.lua` generator |
| `otherApps` | object | *(none shipped by this schema)* | opaque to `hyprnux-ui` | none: no program reads it; every writer keeps it as is |

**There is no separate heading font** (no `fontFamilyHeading` key). KDE has
no separate titles-font role; in-app titles/headings use the resolved
`fontFamily` (same as everything else) unless a caller explicitly reads
`fonts().window_title`. A stray `fontFamilyHeading` in a hand-edited file is
simply ignored, like any other unknown key (see the "preserved unread"
paragraph below); nothing migrates it.

`otherApps` and any key this document doesn't list are **preserved
unread**: `hyprnux-ui`'s `Appearance` struct doesn't model them, its
tolerant deserialize never touches them, and every writer
(`set_user_value`/`remove_user_value`) does a read-modify-write of a single
dotted key on the raw JSON, so they pass through untouched no matter how
many fields this crate does or doesn't understand yet.

The contrast score (`contrastRatio`, `contrastVerdict`) is **not** in this
file — it's derived (the worst-case WCAG ratio from the last contrast
audit), never user-set, and lives in its own state file. See [State file](#state-file) below.

Motion **durations** (`durationFast`/`durationNormal`/`durationSlow`, the
legacy `appearance.motion.*` object) are explicitly **not** part of this
schema — only the `reduceMotion` boolean toggle is; the durations stay in
the shell's own config.

## Legacy → new name mapping

The legacy source is `hyprnux-shell`'s own config file
(`hyprnux-shell/config.json`'s `designSystem` and `appearance` objects,
and its `hyprglass.sync` switches).
Three different moves happen, all handled by
`cascade::map_legacy_layer` before the legacy tier is merged in:

1. **Prefix drop, no renames.** Every `designSystem.<key>` becomes `<key>`
   at the top level of this schema — `designSystem.theme` → `theme`,
   `designSystem.windowControlsStyle` → `windowControlsStyle`, etc. No key
   is renamed in this step.
2. **Three `appearance.*` keys move in, same name.** Only their *location*
   changes — out from under the legacy `appearance` object, alongside the
   former `designSystem.*` keys:

   | Legacy path | New key |
   |---|---|
   | `appearance.accentColor` | `accentColor` |
   | `appearance.fontFamily` | `fontFamily` |
   | `appearance.fontFamilyMono` | `fontFamilyMono` |

   Every other legacy `appearance.*` key (`roundWindows`, `adaptiveContrast`,
   `panelReadability`, `motion.*`) has no equivalent in this schema and is
   simply not carried over — it stays exactly where it is, read only by
   whatever in `hyprnux-shell` still reads it directly.
3. **The five glass switches move into `glass.usage`, same names.** Each
   `hyprglass.sync.<use>` that holds a boolean becomes `glass.usage.<use>`;
   any other value is not carried over, and `hyprglass.enabled` stays in the
   shell's config:

   | Legacy path | New key |
   |---|---|
   | `hyprglass.sync.windows` | `glass.usage.windows` |
   | `hyprglass.sync.hyprnuxApps` | `glass.usage.hyprnuxApps` |
   | `hyprglass.sync.bar` | `glass.usage.bar` |
   | `hyprglass.sync.panels` | `glass.usage.panels` |
   | `hyprglass.sync.desktop` | `glass.usage.desktop` |

   A `glass.usage.<use>` in `appearance.json` overrides the legacy value of
   that use; a tombstone there skips it, as for every other key.

This mapping applies identically to both legacy tiers (`legacy_user_path()`
and `legacy_system_path()`).

## Tier order and resolution

Five tiers, highest precedence first:

1. **new user** — `$XDG_CONFIG_HOME/hyprnux/appearance.json` (`cascade::user_path()`)
2. **legacy user** — `$XDG_CONFIG_HOME/hyprnux-shell/config.json` (`cascade::legacy_user_path()`), key-mapped as above
3. **new system** — `/etc/hyprnux/appearance.json` (`cascade::system_path()`)
4. **legacy system** — `/etc/hyprnux-shell/config.json` (`cascade::legacy_system_path()`), key-mapped as above
5. **default** — the embedded `src/appearance/default.json`, with
   `/usr/share/hyprnux/appearance.json` deep-merged on top when installed
   (`cascade::default_value()`), so a key the installed file doesn't have
   yet keeps its embedded default — the embedded copy is the canonical
   source of truth and must equal
   `Appearance::default()` (guarded by
   `appearance::tests::default_matches_embedded_default_json`)

(`$XDG_CONFIG_HOME` falls back to `~/.config` in the usual way.)

### Leaf-level deep merge

Merging happens at the level of individual JSON leaves, recursively through
objects: a tier that sets only `roundness` doesn't need to repeat every
other key, and every sibling leaf falls through to the next tier down. This
applies independently at every depth — a tier can override
`fontSizes.body` alone and leave `fontSizes.caption`/`heading`/`mono` to
resolve from lower tiers.

### Arrays are leaves

A JSON array is **never** merged element-by-element or index-matched: like
any scalar, a higher tier's array fully replaces a lower tier's array at
that same key. (No key in this schema is an array, but `otherApps`'
opaque contents may hold one, and the merge treats it the same way.)

### Tombstones (new-user tier only)

An explicit JSON `null` written into the **new-user** tier is not a value —
it's a tombstone. Instead of the leaf/subtree becoming `null`, resolution
for that leaf/subtree **skips the legacy-user tier** and continues at new
system → legacy system → default, exactly as if the new-user tier had never
mentioned that key. This is what lets `remove_user_value` (which
Settings' "reset to default" calls) undo a new-user override
without also needing to know about — or edit — whatever the legacy shell
config still has set for the same key.

A tombstone can sit at any depth: `{"fontSizes": null}` reverts the whole
group (both to whatever new/legacy-etc/default would otherwise resolve),
while `{"fontSizes": {"body": null, "caption": 13}}` reverts only `body`
and leaves `caption` (and `heading`/`mono`, untouched by this object)
resolving normally. A tombstone on a key no tier below legacy-user has
(`glass.apps.<id>` set only by the user) removes the key: it never
resolves to `null`.

`null` in any tier other than new-user is not treated specially — merged
like any other JSON value (which will normally just make that leaf literal
`null`, an unusual thing to hand-write there).

`hyprnux-ui/docs/appearance-merge-vectors.json` is the executable
spec for all of the above: a set of `{tiers, expected}` cases covering leaf
merges, both tombstone shapes, arrays-as-leaves, the legacy name mapping,
and type-mismatched ("bad") values. `cascade::tests::merge_vectors_match_expected`
runs every case in Rust; the shell's QML loader runs the same file so both
implementations are checked against one, single-sourced spec rather than
against each other.

## Writer rule

Every writer in `cascade.rs` — `set_user_value` and `remove_user_value` —
follows the same shape:

1. Read the target file as a JSON object (a missing/malformed/non-object
   file reads as `{}` — never an error).
2. Modify **exactly one** dotted key in memory (`set_dotted`), leaving
   every other key — known or not — untouched.
3. Write atomically: serialize, write to a temp file in the same
   directory, then `rename` over the target. A reader (including this
   crate's own inotify watcher) never observes a partially-written file.

None of these ever touches more than the one key it was asked to change —
there is no "rewrite the whole file from memory" path anywhere in this
module, which is what makes it safe for `hyprnux-ui`'s cascade, the Settings
appearance store and the shell to share the same file live.

## Writers

The new user file (`cascade::user_path()`) has two writers:
`hyprnux-settings`' appearance store, through
`set_user_value`/`remove_user_value`, and `hyprnux-shell`'s
`DesktopAppearance.set()`: one key per call, then a debounced flush re-reads
the file and writes only the pending keys, atomically. Neither
`hyprnux-appearance` nor `hyprnux-ui` calls
`set_user_value`/`remove_user_value` itself.

Nothing writes the keys this cascade reads from the legacy user file
(`cascade::legacy_user_path()`): `designSystem.*`, and
`appearance.accentColor`/`fontFamily`/`fontFamilyMono`. The shell and
Settings still write their own sections of it.

[`watch.rs`](../src/appearance/watch.rs) never `create_dir_all`s a tier's
directory (that would materialize `~/.config/hyprnux/` on every machine
running an app linked against this crate) — see that module's own doc for
how it instead watches the nearest existing ancestor directory and promotes
the watch once the real directory appears.

## System tier edits

`/etc/hyprnux/appearance.json` (the new-system tier, `cascade::system_path()`)
is an **admin/machine-wide** override, not something any regular app writes
directly — writing it needs root. **`hyprnux-ui` never elevates and never
writes `/etc`**, on either tier (new or legacy): it only reads both.

`hyprnux-settings` is the one writer, through its own existing
elevated path (a fixed pkexec'd script, argv, content on stdin, mktemp +
atomic `mv` — the same mechanism it already uses elsewhere for root-only
edits, unrelated to this cascade). `hyprnux-ui` provides the same kind of
pure, tested helpers `set_user_value`/`remove_user_value` are built from,
one tier down, so Settings' elevated writer doesn't reimplement this
module's read-modify-write or merge semantics on its own:

- **`cascade::with_value(doc: Value, key: &str, value: Value) -> Value`** —
  pure read-modify-write of one dotted leaf: returns `doc` with `key` set to
  `value`, creating intermediate objects as needed, every other key at every
  level left untouched. `value: Value::Null` stores a literal JSON `null` —
  this function itself has no opinion on what `null` means; that's decided
  by whoever reads it back through the tombstone-aware merge (see below).
  If `doc` (or an intermediate segment along `key`'s path) isn't an object —
  a stray scalar, an array, `Value::Null` itself — it's **replaced outright
  by a fresh object** holding just `key`: there is no "other key" to
  preserve on something that was never an object, so this discards it
  rather than merging into it or erroring. `set_user_value`/
  `remove_user_value` use it for their own in-memory half (their I/O —
  which file, the atomic temp-file-then-`rename` — is their own);
  Settings' elevated `/etc` writer uses it the same way for its
  own in-memory half, before handing the result to its pkexec'd atomic
  write.
- **`cascade::system_reset(doc: Value, key: &str) -> Value`** —
  `with_value(doc, key, Value::Null)`: restores the shipped/admin value by
  writing a tombstone into the new-system tier, so a
  `legacy_system_path()` (`/etc/hyprnux-shell/config.json`) value
  underneath it can't reappear — same reasoning as `remove_user_value`, one
  tier down.
- **`cascade::system_effective_value() -> Value`** — what Settings shows for
  an elevated control: the resolution **without** the two user tiers —
  default → legacy system (mapped) → new system, per-leaf deep merge, same
  rules as the five-tier merge above. A tombstone (`null`) written into the
  new-system tier by `system_reset` skips exactly the legacy-system tier for
  that leaf/subtree, falling through to default — the same one-tier-down
  skip the new-user tier's own tombstones apply against the legacy-user
  tier. Built from the same internal tier-merge helper `effective_value`
  uses, so the two resolutions can't drift apart. The two user tiers are
  not read at all here: an elevated control's "what does the system say"
  view must not be masked by whatever the current account's own preferences
  override — that's what the full `effective_value()`/`load()` cascade
  shows (nothing above is fed back into the five-tier merge; a
  `system_reset` tombstone reaches the *full* cascade seen by `load()`
  through the ordinary per-leaf merge).
- `cascade::legacy_system_path()` is public (`/etc/hyprnux-shell/config.json`)
  — the counterpart to `system_path()`, so Settings' elevated reader can
  know both `/etc` locations without re-deriving them.

`docs/appearance-merge-vectors.json` has a matching set of `"system":
true` vectors (a new-system value overriding default, a legacy-system value
mapped in, a new-system tombstone skipping legacy-system, nested objects
merging per-leaf, and the two user tiers being present in the file but
ignored) — `cascade::tests::merge_vectors_match_expected` runs a `"system":
true` vector against the same system-only resolution
`system_effective_value` uses instead of the plain five-tier `merge_tiers`.

## Glass looks

`glass` follows the same per-leaf cascade and tombstone rules as every other
key in this file: a tier can override just `glass.default` and leave the rest
to lower tiers, `{"glass": null}` tombstones the whole section,
`{"glass": {"default": null}}` just the one leaf. A JSON `null` anywhere
inside the section means that key is absent.

A **look** is one glass material (hyprglass's own field names and units), with
optional `dark`/`light` overrides, an optional `inherits` naming another look,
and an optional label and description. The full rules live in
`hyprnux-appearance/src/glass/looks/mod.rs`.

```json
"glass": {
  "default": "frosted",
  "slots": { "shell": "hyprnux-shell" },
  "apps": { "foot": "clear" },
  "layers": { "quickshell:bar": "subtle" },
  "looks": {
    "my-look": { "label": "Mine", "inherits": "frosted", "blur_strength": 2.0, "dark": { "adaptive_dim": 0.2 } }
  },
  "layerDefaults": { "mask_threshold": 0.001, "mask_feather": 0.0 },
  "dialog": { "blur_strength": 2.0, "dark": { "tint_color": "#20202860" } }
}
```

- `default` — the desktop's default style, a look name (included or yours).
  Absent, or an unknown name, means each area uses its own Hyprnux look.
  It never holds an area's own Hyprnux look.
- `slots.apps` / `slots.shell` / `slots.small` — the look of one area: app
  windows; the shell's layer surfaces (bar, pop-outs, notifications, OSD);
  small elements (dialogs, the veil behind them, glass buttons inside a
  window). Absent means the area follows `default`. The veil takes the small
  look's blur and tint, without its optics: it never refracts, splits colors
  or rims the page behind the dialog.
- `apps` — app id -> look name, for that app's windows.
- `layers` — full layer namespace (for example `"quickshell:bar"`) -> look
  name, for one of the desktop's own layer-shell surfaces. A namespace key
  **must not contain `.`**: Settings writes `appearance.json` through dotted
  key paths (`cascade::with_value("glass.layers.<ns>", …)`), so a dotted
  namespace couldn't be addressed that way. No Hyprnux layer namespace has one.
- `looks` — your own looks by name. A name matching an included look overrides
  it **field by field** (label, description, `inherits`, then each field of the
  shared, `dark` and `light` parts), never wholesale. A new name is added as is.
- Included looks: `hyprnux-apps`, `hyprnux-shell`, `hyprnux-small` (the
  area's own Hyprnux look), then `frosted`, `clear`, `solid`, `high_contrast`,
  `subtle`, `glass`, `pomme` and `hyprnux-terminal` (the terminal's glass,
  `apps.foot` of a new account). They ship in `hyprnux-appearance`'s embedded
  `src/glass/looks.json`, which hyprnux-shell keeps a verbatim copy of
  (its `config/glass-looks.json`); they are not stored in `appearance.json`.
- Two material fields set a finish rather than optics: `noise_strength` (a
  fine still grain; `0` none, about `1` strong, default `0`) and `xray` (only
  the wallpaper shows through the glass, never the windows under it; default
  off). `xray` takes `true`/`false` or the plugin's `0`/`1`, and is written
  back as `0`/`1`.
- Seven material fields are drawn by the compositor only; apps' own glass
  ignores them. Each default leaves the glass as it is, and zero, a negative
  value or NaN reads as off:

  | Field | Range | Default | Effect |
  |---|---|---|---|
  | `edge_thickness_px` | `≥ 0`, logical px | `0` | The rim's width; `0` keeps the relative `edge_thickness`. The plugin caps it at half the surface's smaller side when drawing. |
  | `edge_height` | `0..=500`, logical px | `0` | Height of a lens along the edges; `0` keeps the soft edge. |
  | `fresnel_reflection` | `0..=1` | `0` | How much that lensed edge reflects; nothing while `edge_height` is `0`. |
  | `focus_light` | `0..=1` | `0` | Light on the active window's glass. Windows only. |
  | `focus_light_color` | `#RRGGBBAA` | `#FFFFFF00` | That light's color; its alpha says how much it replaces white. |
  | `frost` | `0..=1` | `0` | Blurs the glass further where other windows lie behind it. Windows only. |
  | `frost_blur` | `0..=10` | `3` | The extra blur of frost, in `blur_strength` units; nothing while `frost` is `0`. |

  Each is resolved like any other field (shared, `dark`, `light`, `inherits`)
  and clamped to its range.
- Every material field is individually tolerant: a field with the wrong JSON
  shape is dropped, with a one-line stderr warning, and the look keeps
  resolving for every other field.
- `layerDefaults` — the options every glassed layer surface takes unless the
  layer sets its own (hyprglass's `layers:mask_threshold` and
  `layers:mask_feather`): `mask_threshold`, the alpha below which a layer's
  pixels get no glass (default `0.001`), and `mask_feather`, the alpha over
  which the glass fades in above it, for soft rounded edges (default `0`).
  Both are alphas in `0..=1`; a value out of that range or of the wrong type
  reads as unset. Read with `glass::LayerDefaults::from_glass_json`; it is
  not part of `LooksConfig`, since it plays no part in resolving a look.
- `dialog` — fields laid over the fixed dialog material, the glass of a dialog
  panel that asks for it (`DialogMaterial::Named`) and of the veil that blurs
  behind it (`Veil::Blur`, which takes this material's blur and the small
  veil's tone). The material shape: fields plus optional `dark`/`light` parts,
  each laid over its own **field by field**; `inherits` is not read, a bad
  field is dropped with a warning, and absent or `null` keeps the built-in
  material. The built-in one is `looks.json`'s `dialog`: `hyprnux-small` with
  `edge_thickness` 0.03, `refraction_strength` 0.6, `chromatic_aberration`
  0.05, `lens_distortion` 0.15 and `blur_strength` 1.5. It is no look: no
  picker lists it and no area can name it. Read with
  `glass::dialog_override` into `Appearance::glass_dialog`, not part of
  `LooksConfig`; apps pick it up on the next `apply_appearance`.

**Resolution.** For an area (and an app id or layer namespace), the first
match wins: `apps[app id]` or `layers[namespace]`, then `slots[area]`, then
`default`, then the area's own Hyprnux look (`hyprnux-apps`, `hyprnux-shell`
or `hyprnux-small`). Each step counts only when it names a known look; an
unknown name falls through, never an error. `slots.<x>`, `apps.<id>` and
`layers.<ns>` may hold the area's own Hyprnux look to keep the original glass
whatever `default` is. Dropdowns and pickers use one fixed menu material that
no key changes. The look's `inherits` chain is then flattened, the theme's
`dark`/`light` part laid over the shared one, and the hyprglass plugin's
defaults fill what is left.

**Reading it.** `cascade::load` fills `Appearance::glass_looks` with
`LooksConfig::from_json`; `HyprnuxTheme::apply_appearance` stores it, and an
app calls `HyprnuxTheme::set_app_id(&str)` once at startup so `apps` has
something to match. `theme.glass(role) -> GlassPreset` is what every glass
call site renders: window -> `apps` slot (for this app), panel and
notification -> `shell`, item, dialog and scrim -> `small`, menu -> the
fixed menu material. Window tags are `hyprglass_preset_hx-<look>-window`, with
`hyprnux` in place of the look name for the area's own Hyprnux look;
`hx-hyprnux-menu` for menus, `hx-<small look>-dialog` and `-scrim` for the
rest.

**Older sections.** A section with none of `default`, `slots` and `looks` but
with a `preset`, `presets` or `materials` key is migrated in memory: `preset`
becomes `default` (`"hyprnux"`, `"clear_menus"` or an unknown name give none),
each preset becomes a look holding its resolved window material, `apps` and
`layers` entries naming the old default are dropped, and `materials` and
`presets` go. Settings rewrites the file in the new shape on its first write.

Shared vectors for ports: `hyprnux-appearance/docs/glass-looks-vectors.json`
(resolution) and `docs/glass-migration-vectors.json` (migration), in the same
folder.

## Theme schedule

`themeSchedule` is read only when `theme == "system"`: it gives `system` a
real day/night rhythm instead of mirroring the XDG portal, since a bare
Hyprland setup has nothing writing to that portal. It follows the same
per-leaf cascade/tombstone rules as every other object in this file — a
tier can override just `themeSchedule.mode` and leave
`location`/`customStart`/`customEnd` to resolve from lower tiers.

```json
"themeSchedule": {
  "mode": "daynight",
  "location": "auto",
  "customStart": "19:00",
  "customEnd": "07:00"
}
```

```json
"themeSchedule": {
  "mode": "daynight",
  "location": "manual",
  "lat": 48.87,
  "lon": 2.33,
  "customStart": "19:00",
  "customEnd": "07:00"
}
```

- `mode` — `"daynight"` (default): dark between sunset and sunrise at
  `location`. `"customTimes"`: dark within a fixed daily
  `[customStart, customEnd)` window, ignoring `location`/`lat`/`lon`
  entirely.
- `location` — `"auto"` (default) or `"manual"`. Any other value degrades
  to `"auto"` rather than erroring. **Not** an object: Settings can only
  write scalars to dotted keys, so a manual override can't live nested under
  `location` as `{"lat", "lon"}` — see `lat`/`lon` below instead.
- `lat`/`lon` — optional numbers, top-level siblings of `location`
  (`themeSchedule.lat`/`themeSchedule.lon`), read only when
  `location == "manual"` (`lat` `-90.0..=90.0`, `lon` `-180.0..=180.0`, East
  positive) — see `ThemeSchedule::manual_coordinates`. Missing, non-numeric,
  or out of range: behaves exactly like `location == "auto"`. Not shipped in
  the default tier (`src/appearance/default.json` has no `lat`/`lon` keys
  at all — absent, not `null`). When `location` resolves to `"auto"` (either
  set directly, or a `"manual"` value that degraded per the previous
  paragraph), the coordinates instead come from `auto_location` — see
  `hyprnux-appearance/src/appearance/daynight.rs`'s `auto_location` —
  derived from the system timezone with zero external services
  (`readlink /etc/localtime` -> IANA zone -> `zone1970.tab`/`zone.tab`
  lookup). If `auto` can't resolve a location at all either (a `UTC`/`Etc/*`
  zone, or no `zone1970.tab`/`zone.tab` present), `daynight` mode falls back
  to `customTimes`'s fixed `19:00`/`07:00` default — **not**
  `customStart`/`customEnd`, which belong to `customTimes` specifically.
- `customStart`/`customEnd` — `"HH:MM"`, 24h, defaults `"19:00"`/`"07:00"`.
  An unparsable string degrades to that one field's own default. Wraps
  midnight when `customStart > customEnd`; `customStart == customEnd` is an
  empty interval — always light, no transition ever scheduled.
- Sunrise/sunset is the NOAA Solar Calculator spreadsheet's own closed-form
  formulas (hand-written, no new dependency) — see `daynight::sun_times`'s
  doc for the exact formula order and `docs/daynight-vectors.json` for the
  cross-checked vectors (zone parsing, sun times, and full schedule
  evaluation), which `hyprnux-shell`'s own JS port runs against too (same
  convention as `docs/appearance-merge-vectors.json`/
  `docs/glass-looks-vectors.json`). A polar-day/polar-night result
  resolves to a fixed light/dark with the next local midnight as the next
  re-evaluation point.
- Runtime resolution (`appearance::system_theme`) recomputes exactly at the
  next transition instant via a `CLOCK_REALTIME` timerfd (not polled), and
  on any appearance-cascade or `/etc/localtime` filesystem change — see
  that module's own doc.

## Color scheme (Material You)

`colorScheme` picks which accent source the theme follows. Tolerant per
field, same convention as `themeSchedule` — a tier can override just
`colorScheme.source` and leave `variant` to resolve from lower tiers, and an
unrecognized value in either field degrades to that field's own default
rather than discarding the whole object.

```json
"colorScheme": { "source": "accent", "variant": "tonalSpot" }
```

- `source` — `"accent"` (default): the `accentColor`-based derivation.
  `"wallpaper"`: the theme instead follows a Material You palette for
  `accent`/`accent_container` (and their derived fields) — see
  [Palette file](#palette-file) below. `accentColor` is simply not read
  while `source == "wallpaper"` and a palette is loaded; it falls back to
  being read again if no palette has loaded yet (see that section's
  "missing/malformed" case).
- `variant` — one of `"tonalSpot"` (default), `"vibrant"`, `"expressive"`,
  `"fidelity"`, `"content"`, `"fruitSalad"`, `"rainbow"`, `"neutral"`,
  `"monochrome"` — the full Material You `Variant` vocabulary. Read by
  `hyprnux-palette` (a separate binary — not part of this crate) to pick
  which variant algorithm to derive the next palette with; also carried on
  a loaded palette itself (see below) since a palette on disk may predate
  this field's last change.
- **`hyprnux-ui` never computes a palette itself** — no Material You/image
  decode dependency in this crate. It only *reads* one `hyprnux-palette`
  already wrote (see below); computing one is entirely that binary's job,
  run by `hyprnux-shell`'s `MaterialPalette` service when the wallpaper
  shown changes (published by `Wallpaper.qml`) or
  `colorScheme.source`/`variant` changes.

## Palette file

The resolved palette lives outside this cascade entirely, in
`$XDG_STATE_HOME/hyprnux/palette.json` (falling back to
`~/.local/state/hyprnux/palette.json`) — `appearance::palette::palette_path()`.
Same "derived state, not a preference" reasoning as
[State file](#state-file) below, just a richer shape and a different
producer (`hyprnux-palette`, not `hyprnux-ui` itself).

```json
{
  "version": 1,
  "source": "wallpaper",
  "image": "/path/to/wallpaper.png",
  "variant": "tonalSpot",
  "seed": "#4d8feb",
  "light": {
    "primary": "#...", "onPrimary": "#...",
    "primaryContainer": "#...", "onPrimaryContainer": "#...",
    "...": "..."
  },
  "dark": { "...": "..." }
}
```

- `version` — must be `1`; any other value (or absent) is treated as "no
  palette", same as a missing file.
- `source`/`image` — what the palette was actually seeded from: the
  wallpaper's dominant color (`"wallpaper"`, with `image` its path) or a
  user-picked hex (`"seed"`, `image: null`). Unrelated to `colorScheme.source`
  above — that one picks *whether* a palette applies to the theme at all,
  this one records what the palette file itself was derived from.
- `variant`/`seed` — which variant algorithm produced this palette and the
  source color it started from.
- `light`/`dark` — the full M3 role set for each mode (`primary`,
  `onPrimary`, `primaryContainer`, `onPrimaryContainer`, `secondary`,
  `surface`, `outline`, …), each `"#rrggbb"`. `hyprnux-ui` only
  consumes `primary`/`primaryContainer` (`accent`/`accent_container` —
  see `theme::HyprnuxTheme::resolve_colors`). The accent keeps one Hyprnux
  identity, vivid with white text: `light.primary` in light mode; in
  dark mode, `dark.primary` mixed toward `light.primary` until white text
  reaches 4.7:1 (vectors: `docs/accent-vectors.json`, shared with the
  shell). Every other role is parsed and kept
  (`appearance::palette::SchemeRoles::other`) so consumption can widen
  without another file-format change.
- `appearance::palette::load_palette() -> Option<Palette>` reads it back:
  `None` for a missing, unreadable, malformed, wrong-`version` file, or one
  missing `primary` in either scheme — every other field/role degrades
  individually instead (a bad `onPrimary`, an unknown `variant` name, …)
  rather than invalidating the whole file. Loaded once per
  `appearance::cascade::load()` call (i.e. on startup and on every live
  reload — see below), never polled.
- **Live reload**: `appearance::watch::subscription()` also watches this
  file's own directory (which, like the new-format `appearance.json` tiers,
  may not exist yet — same ancestor-watch/promotion handling), so a fresh
  `hyprnux-palette` run reaches every running `hyprnux-ui` app the same way
  an `appearance.json` edit does, through the one existing
  `Subscription<Appearance>` — no second subscription, no app-level code
  change.

This file is not part of the five-tier cascade above and has no tiers of its
own — a single, always-user-scoped location, written only by
`hyprnux-palette`, never by hand and never by Settings directly.

## State file

The derived contrast score (`contrast::score`) lives outside this cascade
entirely, in
`$XDG_STATE_HOME/hyprnux/appearance-state.json` (falling back to
`~/.local/state/hyprnux/appearance-state.json`) — `appearance::state_path()`.

```json
{ "contrastRatio": 6.2, "contrastVerdict": "aa" }
```

- `contrastRatio` is the worst ratio (`contrast::score`), cut down to one
  decimal so it never shows more than was measured, and `contrastVerdict`
  is `"aaa"` (every text passes and the worst reaches 7:1), `"aa"` (every
  text passes) or `"fail"`. A reader formats the number for its region and
  words the verdict in its language; `appearance::published_ratio` gives
  a ratio it measured itself the same cut.
- `appearance::publish_contrast(ratio, verdict)` writes both in one
  read-modify-write, **only when something changed** (plain
  avoid-needless-writes hygiene: [`watch::subscription`] skips this file,
  so there is no reload loop to avoid).

This file is not part of the five-tier cascade above and has no tiers of
its own — it's a single, always-user-scoped location, written only by
whatever computed the score (never by a person, never by Settings).
