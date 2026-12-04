# Contributing to hyprnux-ui

The design system every Hyprnux GUI app is built from: design tokens → styled primitives → compound components, one `HyprnuxTheme`, real liquid glass, Phosphor icons. No domain logic. The details of every function live in its rustdoc; this guide gives the rules a change must keep and where to start reading.

## Layout

```
hyprnux-ui/
├── docs/                     # appearance schema, merge / type-scale / glass / day-night vectors
├── assets/                   # vendored fonts, SUPER-key glyphs (keys/)
├── examples/showcase/        # Living documentation: one page per component family
├── tests/font_scan_guard.rs  # Every text call carries an explicit theme font
└── src/
    ├── theme.rs              # HyprnuxTheme — the single source of truth for tokens and styles
    ├── appearance.rs         # Re-exports hyprnux-appearance's model; iced color bridge
    ├── appearance/           # palette, watch (live reload), system_theme (day/night)
    ├── app_menu/             # App menus: model, in-window bar, DBusMenu server, appmenu announce
    ├── chrome/               # chrome::Controller — window controls' state, dispatch and overlay
    ├── hyprland/             # hyprctl (+ private hyprctl_runner: bounded runner), window_control, window position, tags
    ├── contrast.rs           # WCAG contrast engine and theme audit
    ├── fonts.rs              # Vendored fonts, installed-family lookup, nearest weight
    ├── shortcut.rs           # Hyprland bind text: parse/format, modifiers, key labels
    ├── icons/                # Phosphor font and the IconName table
    ├── tokens/               # typography, spacing, radii, sizing, motion, elevation, colors, accent, glass, app_icon
    ├── primitives/           # text, button, icon, input, selection, indicator, divider, qr_code,
    │                         #   form_controls, stepped_slider, time_field, glass
    ├── components/
    │   ├── layout.rs         # Shell (app_shell_composed), sidebars and nav items, pages, toolbar
    │   ├── window_chrome.rs  # Window controls cluster, drag region, resize frame
    │   ├── surfaces.rs       # card, section, surface, recessed, raised
    │   ├── data_display.rs   # stat/device/list cards, key/value, badge, status, empty states, avatars
    │   ├── app_icon.rs       # Stand-in tiles for a missing or loading app icon
    │   ├── lists.rs          # Grouped settings-style rows
    │   ├── row_layout.rs     # A list row's line layout: title at natural width, trailing summary
    │   ├── forms.rs          # color_picker, editable_list
    │   ├── feedback.rs       # alerts, dialogs, modal overlay
    │   ├── disclosure.rs     # Content accordion
    │   ├── tooltip.rs, info_tooltip.rs, popover.rs, menu_button.rs, option_picker.rs
    │   ├── action_bar.rs, caption_actions_bar.rs, first_fit.rs, focus.rs
    │   ├── glass_item.rs     # Compositor item glass, with in-app fallback
    │   ├── keycaps.rs, shortcut_field.rs, reorderable.rs, image_cropper.rs, tile_grid.rs
    │   ├── palette_variant_grid.rs, masonry.rs, side_sheet.rs, slideshow_preview.rs
    │   └── scrollbar.rs      # Themed scrollables
    └── internal/             # Not re-exported
        ├── materials.rs, shading.rs, colors.rs # Surface styles and overlays
        ├── engraved.rs, text_fade.rs, state_cache.rs, sized_underlay.rs
        ├── screencopy.rs     # Wayland screencopy
        ├── shortcuts_inhibit.rs # Keyboard-shortcuts inhibitor
        ├── glass_backdrop/   # In-app backdrop glass shader
        ├── subsurface/       # hyprglass_item_v1 client: compositor item glass
        └── liquid_glass/     # Screencopy liquid glass pipeline
```

## Rules

These are contracts other packages rely on. Breaking one is a bug, whatever the tests say.

- **Tokens are the only source of raw values.** No literal color, radius, shadow or size in a primitive or component. A tier's radius comes from `theme.radii_for(level)`, its container style from `theme.surface_style(level, elevation)`, a shadow from `theme.shadow(elevation)`.
- **The theme is applied, never hand-built.** An app loads the cascade, calls `theme.apply_appearance(&appearance, scheme)` and re-applies on every `appearance::subscription()` / `system_color_scheme_subscription()` emission. Accents and colors follow the theme everywhere; nothing hardcodes the accent.
- **Glass is primary, opaque is the fallback.** In `MaterialMode::Glass` surfaces are real glass; `MaterialMode::Opaque` (reduce transparency, increase contrast, no compositor blur) gets the flat tier tints. A new surface supports both.
- **Every text sets a theme font.** Fonts resolve through `theme.fonts()`, `theme.text_at_weight(w)` or `theme.font_at_weight(role, w)` — never `tokens::FONT_SANS`/`FONT_MONO` outside `tokens/typography.rs` and `fonts.rs`, never a hand-built `Font { weight, .. }`. `tests/font_scan_guard.rs` enforces all three; a deliberate exception carries a `// font-scan-allow: <reason>` marker.
- **Contrast is audited, not assumed.** A text color, tier floor or vibrancy change keeps `contrast`'s tests green. One luminance and contrast measure exists: `hyprnux_appearance::color::Rgba::{relative_luminance, contrast_ratio}`, shared with the shell; `contrast::{relative_luminance, contrast_ratio}` are its `iced::Color` bridges.
- **`_strong` is two contracts.** `accent_strong` is 4.7:1, for text and fills carrying text; `success_strong`, `warning_strong` and `danger_strong` are 3:1, for a drawing (like `accent_graphic`), never for text.
- **No timers, no polling.** Change detection is inotify, an event socket or `iced::window::frames()`, on a dedicated thread when it blocks. A widget's `draw()` never blocks and never reads a Wayland socket.
- **`hyprctl` runs only through `hyprland::hyprctl`**: the live socket checked and refused in a test build here, then the private `hyprland::hyprctl_runner` module (formerly a separate crate, folded in): the absolute `/usr/bin/hyprctl`, arguments checked, killed at its timeout or past `MAX_OUTPUT` bytes, argv only (never a shell string), typed errors. Dispatches pick the Lua or classic dialect through `window_control::backend()`, detected once per process.
- **No user-facing English in a built-in.** A component that shows text has a `_with_labels` (or `_with_format`) sibling taking a small `Default` struct of strings; the plain function keeps the English defaults. Shortcut hints keep Hyprland's literal syntax.
- **Keyboard reachable.** Every interactive control is wrapped in `components::focus::Focusable` (Tab traversal, focus-visible ring, Enter/Space). A disabled control is not a Tab stop.
- **An exported app-menu row is a shortcut, never a confirmation.** Any process of the session can click it: a row that deletes, resets, runs as root or can't be undone opens the app's own confirmation.
- **This crate never elevates, never writes `/etc` and never writes the user's `appearance.json`.** Settings' appearance store (`cascade::set_user_value`/`remove_user_value`) and the shell's `DesktopAppearance.set()` write that file; Settings owns the elevated writer and reuses `cascade::with_value`/`system_reset`.
- **A token change regenerates the shell's token file in the same change.** hyprnux-shell reads the design tokens from its own `config/design-tokens.json`, written by the `tools/design-tokens` program of this repository: from the repository root, `cargo run --manifest-path tools/design-tokens/Cargo.toml -- <path of that file>` writes it, and the same command without a path prints it to standard output, to compare with the copy the shell has. The shell also keeps verbatim copies of `hyprnux-appearance`'s `default.json`, `src/glass/builtins.json`, `src/glass/looks.json` and the vector files in its `docs/`, and its tests compare them, so a change to one of those files is copied over in the same change.
- **Every new component is on a showcase page** in the same commit.
- **The API grows by siblings.** A new option is a sibling function (`_with_labels`, `_disabled`, `_styled`, `_maybe`) or a builder method, so existing call sites compile unchanged. A public signature change lands in one commit with every consumer adopting it.
- **A new behaviour of a shared component comes behind an option of the call, off by default: the default is the old rendering.** A behaviour (cutting a name, accenting the open entry, filling the width, taking keys) is a field of the component's `…Options` that the app wanting it turns on in its own call; a shared value (a width, a colour) stays a theme token. The render goldens (`src/render_golden/`, files under `tests/golden/render/`, `cargo test render_golden`) pin every shared component another app calls; changing one is a `test(golden)` commit of its own that names the apps whose screens change. Another crate's tests record its own screens with the `test-support` feature (`render_golden::record`).
- **No backward compatibility with ourselves before the first release.** An unknown stored value loads as the default (`cascade::deserialize_tolerant`); no migration code.

## Theme

`HyprnuxTheme` owns every token, produces the iced `Theme` and every style helper.

```rust
let mut theme = HyprnuxTheme::new(has_blur);
theme.apply_appearance(&appearance, system_scheme);   // every Appearance field at once
theme.colors().accent;                                // tokens
theme.radii_for(SurfaceLevel::Regular);               // roundness-aware tier radius
theme.surface_style(SurfaceLevel::Thin, Elevation::Recessed);
theme.fonts().text;                                   // resolved font per role
theme.font_at_weight(FontRole::Menu, Weight::Medium); // nearest weight the family has
theme.motion();                                       // durations; all zero under reduce motion
theme.glass(Role::Menu);                              // the glass a role draws, from the looks
theme.shell_layout();                                 // (NavStyle, ShellComposition)
theme.toggle_window_theme();                          // this window only, see below
```

- **A window's own theme.** An app's light/dark switch never writes the desktop's theme: its handler calls `theme.toggle_window_theme()` (returns `is_dark`, for `hyprland::signal_theme`). The override lives in memory (`set_window_theme(Option<bool>)`), wins over every `apply_appearance` until dropped, and dies with the app; the switch then reads "System theme". The desktop's theme stays in Settings.
- **Reduce motion.** `motion()` is `Motion::instant()` while it's on, which is all most transitions need. A primitive whose reduced form is a different drawing (the animated spinner becomes the static glyph) reads `theme.reduce_motion()` itself.
- **Window state.** `theme.window_state()` is the chrome's live floating/pinned/fullscreen state, set by `chrome::Controller::sync_theme` (see Window chrome); layout code that depends on it reads it there.

## Materials and elevation

- **Tiers (`SurfaceLevel`).** `Base` (window/page), `Thin` (chrome, sidebar), `Regular` (cards, sections), `Thick` (dialogs, text-heavy panels). Opacity is a contrast-audited floor per tier and mode; `vibrancy` may lower `Thin`/`Regular` to a hard minimum, `increase_contrast` raises every alpha and pins vibrancy to 0. The numbers live in `hyprnux-appearance::surface` and are checked by `contrast`'s tests.
- **Elevation is light, not opacity.** `Recessed` (the sidebar well: it darkens itself with `RecessTint`, no shadow), `Flat` (content), `Raised` (floating toolbars, popovers), `Overlay` (dialogs). One light direction, top-left.
- **Never round a plane unless a real surface sits on that corner.** A container paints its fill at its own rounded geometry, so a rounded corner on a plane shows a wedge of whatever is under it. Rounded corners come from real cards (`Card`/`Panels` compositions).
- **No real shadows on the shell.** iced's quad shadow is the quad's own rounded box with a smoothstep falloff, not a blur; under a seam it reads as a hard wedge. Composed shells use `Elevation::Flat` everywhere.
- **Glass intensity** (`GlassIntensity`): `Transparent`, `Clear`, `Regular` (default, "Standard" in Settings), `Frosted`. The alpha table lives in `hyprnux_appearance::surface::GlassAlphaTable`, per theme. Known trade-off, not fixed: with `Clear`, the sidebar is unreadable in dark mode over a white window. The internal shader presets keep their own names (`subtle`/`standard`/`punchy`).
- `components::surfaces::{card, section, surface, recessed, raised}` are the ready-made stacks.

## Layout and shell

- **`app_shell_composed(composition, sidebar, content, controls_overlay, theme)`** builds every app window. `ShellComposition::{Flush (default), Card, Panels}` × `NavStyle::{Sidebar (default), Rail}` are all user settings; read them with `theme.shell_layout()`, never hard-code one.
  - `Flush`: sidebar with its recess tint and a trailing hairline, content flush and square.
  - `Card`: a bare sidebar on the window glass, content in one `Regular` card inset by the gutter.
  - `Panels`: both are cards on the glass.
  - Card radius derives from the real Hyprland window rounding (`hyprland::window_rounding()`, cached) minus the gutter.
- **Sidebars.** `sidebar_draggable` and `sidebar_rail` (bare when the composition wraps them); the brand row is a drag region and carries the window title. `nav_item`, `nav_item_icon_only`, `nav_item_rail`, `nav_group_header`; a disabled nav item takes `on_press: None`.
- **Rails.** `sidebar_rail` / `sidebar_rail_with(brand: Option<IconName>, items, bottom, background, on_drag, SidebarRailOptions { wide, fill, keys }, theme)` (`sidebar_rail_width`, or `sidebar_rail_width_wide` with `wide` for names longer than a word). By default the entries sit in a centred column as wide as the widest (`nav_rail_item_width`, 56px), an entry's name wraps under its icon, the open one is the pill with its label in `text_primary`, and the rail takes no key. Opt-in, per call: `fill` (the column and the bottom items fill the rail less `spacing.xs` each side), `keys` (Up/Down/Home/End walk the entries, never into the bottom items, Tab still leaves, and the rail scrolls to show the focus; those keys no longer reach the app). `nav_item_rail_with(icon: impl Into<ItemIcon>, label, active, NavRailOptions { badge, tooltip: Option<RichTooltip>, highlighted, cut_label, accent_active, fill }, on_press, theme)` is the one variant for a tile or initial icon, a corner badge (`NavBadge::Dot(SemanticColor)` included), a rich tooltip to the right and a capture's forced hover; opt-in, `cut_label` (the name on one line cut with "…", whole in a tooltip while cut, every entry one height), `accent_active` (the open entry's label in `accent_text`, semibold) and `fill` (the entry fills a `fill` rail's width). `sidebar_with_rail(rail, sidebar, background, theme)` puts a bare rail and a bare sidebar in one slab, the rail's edge drawn over it. `app_shell_without_sidebar(composition, content, controls_overlay, theme)` is the shell with no sidebar (a top level's arrival screen).
- **Pages.** `page`, `page_with` + `PageOptions` (wide, title-row actions, a draggable title, a scrollable id), `page_fill_*` (no scrolling body, e.g. to center an empty state). `sub_page_header` for a drill-in page's back control and title (content, not chrome).
- **Window title row.** It shows only with `showWindowTitle`, cut with "…" when it doesn't fit beside the controls (`primitives::heading_fitting`). Hidden, the row keeps only what sits in it (`brand_row_height`) and the nav moves up.
- **Text legibility.** `TextLegibility::{Standard, Enhanced, Maximum}` darkens light mode's muted ink (and, for `Maximum`, backplates sidebar labels through `primitives::text::recessed_legible_text`).

## Window chrome

- **One overlay.** `chrome::Controller::controls_overlay(_with_labels)(theme, on_action)` returns the controls layer (or `None`), and `app_shell_composed` stacks it over the sidebar (left corner) or the content pane (right, center). There is no title strip and the page header doesn't carry the controls.
- **Styles** (`ChromeStyle`): `Handle` (default: a grab bar that shows the dots on hover, nothing moves), `Dots`, `Menu` (a "•••" badge and its popover), `None`.
- **Sides** (`WindowControlsSide`): `Left`, `Center` (default), `Right`. Only the handle centers; `Dots`/`Menu` read `Center` as `Right` (`for_style`). Close sits at the edge it's nearest: first in the left corner, last otherwise, the same order `gtk_decoration_layout` gives GTK apps. The right corner clears the content scrollbar (`window_chrome::zone_inset`).
- **Sizes.** `Sizing::chrome_dot` (16) sets the cell, edge and band in macOS's proportions (`Sizing::with_chrome_dot`). Glyphs are vector geometry, half the dot, never font glyphs (font metrics are never symmetric).
- **Pin** shows on a floating window only: a tiled window has three dots, and the menu's Pin row is disabled.
- **Wiring, identical in every app:** a `Message::Chrome(chrome::Msg)` variant; `Controller::subscription()` and `update()` mapped through it; after each `update`, `controller.sync_theme(&mut theme)` so the layout knows the live window state. The controller fetches state on open/focus and after a dispatch, then follows Hyprland's event socket for changes made from outside (keybinds, other tools). Dispatches are optimistic, then verified once.
- **Resize.** `resize_frame_when(content, state.floating, on_resize)`, never a choice between `resize_frame(content)` and bare `content`: the two trees differ in shape, so switching rebuilds `content` and loses its scroll and focus.
- **Gap:** the cluster's glyphs and the resize frame are mouse-only (one canvas behind one `MouseArea`, not per-glyph targets).

## Controls

- **Buttons** (`primitives::button`, `button_sized`, `button_with_icon`, `icon_button`, `link_button`; `button_disabled` is a separate function since iced disables a button only by omitting `on_press`). Height via a fixed, centered container: iced's `Button` places content at its padding box's top-left.
- **Text fields** (`text_field`, `text_field_disabled`, `text_editor_field` for multi-line: never draw one `text_editor::Content` in two editors). Placeholders use `theme.placeholder_ink()`.
- **Install button.** `components::install_button(_with_labels)(label, InstallState::{Idle, Working { progress, phase }, Done, Failed}, InstallButtonOptions { size: Full | Compact, tab_stop, disabled, spinner_angle }, on_press, theme)`: the caller picks the label and gets only a press, also while working. Every state keeps the widest label's width (`internal::as_wide_as`). The compact pill is opaque, its accent label derived to 4.7:1 on it. An app with progress rings must not enable `antialiasing` (several canvases per frame).
- **Badges.** `nav_item_with_badge` (the label wraps beside the badge; `nav_item_with(…, NavItemOptions { badge, cut_label: true }, …)` cuts it with "…" instead, as `nav_item_indented_with_badge` always does), `nav_item_rail_with_badge` (`NavBadge::{Count, Text, Dot(color)}`; `Dot(color)` is `IconBadge::Dot`'s disc on a meaning's colour, `Accent` for something new, `Warning` for something to check, and needs the entry's tooltip to say what it means) and `icon_button_with_badge(_id)` (`IconBadge::{None, Dot, Count, Glyph(icon, meaning), Progress}`) share `primitives::count_badge`: an opaque pill, accent for a count, neutral for text; 0 draws nothing, past 99 reads "99+". The corner badge never changes the button's size, and a dot needs the caller's tooltip. `IconBadge::Progress { fraction, count }` adds a ring around the icon (`Some(f)` fills from the top, clamped to 0..=1; `None` turns) plus the count pill; the turn comes from a `phase` the caller owns (`icon_button_with_badge_phase(_id)`, phase = `indeterminate_phase(elapsed)` redrawn by `spinner_ticks()`), the widget keeps no state, and under reduce motion `None` shows the static spinner glyph (a still arc would read as a fraction). `IconBadge` is `PartialEq` only (it holds an `f32`).
- **Search.** `search_field`; `search_field_with_id` takes focus from the app through `focus_search_field(id)` (never by itself); `search_field_with_keys` also offers Up, Down, Escape and Enter to `on_key` while focused (not with Ctrl, Alt or Super), and a key it takes never reaches the field. `option_picker::focus_search` is the picker's own field, not this one.
- **Selection** (`toggle`/`switch`, `checkbox`, `checkbox_row`, `radio_group`, `segmented_control`, `theme_toggle(_with_labels)`). A radio group is one Tab stop; arrows move and publish the selection.
- **Pickers.** `pick_list` (on `Popover` + a canvas trigger), `option_picker` (searchable, each row in its own font, caller-owned `OptionPickerState`, pure `update` reducer; the module doc has the wiring), `pick_list_disabled` / `OptionPickerConfig::disabled` build no interactive machinery at all.
- **Sliders.** `slider`, `slider_with_release`, `slider_disabled`, `stepped_slider`; arrow keys step and fire `on_release` once the key comes up.
- **Numbers and time.** `number_input(_with_format)` with `NumberFormat` separators, `time_field`.
- **Shortcuts.** `shortcut::Shortcut` round-trips any Hyprland bind text losslessly (`parse(s).to_hyprland() == s`); `from_capture` formats canonically. `KeyLabels` is the caller's translation table. `components::keycaps` renders one key per entry; `shortcut_field` is a Tab stop that a click, Enter or Space starts recording, keeping the focus while it records; it records a combo (Escape cancels, Backspace clears, each with a modifier is a real combo) and inhibits compositor shortcuts while recording.
- **Lists.** `list_row`, `list_row_selected` (tone: `RowTone::{Normal, Disabled, Muted}`), `list_row_pressable(_selected)`, `checklist_row`, `grouped_list`, `group_header(_disclosure)`, `reorderable_list_with(ReorderOptions)` (build options with `..Default::default()`).

## Feedback and overlays

- **Skeletons.** `skeleton_line`, `skeleton_block`, `skeleton_circle` take a `phase` the caller owns: `skeleton_phase(elapsed since loading began)`, redrawn by `skeleton_ticks(theme)` (frames, none under reduce motion) only while one is on screen. `text_primary` at a low alpha on any surface, with one soft band sweeping across the view (each skeleton draws its slice, so lines and blocks read as one reflection; the view is the nearest scrollable's visible area, so two scroll areas side by side each run their own band); a fixed mid-tone under reduce motion. Build a placeholder at the final size of what it stands for.
- `alert`, `dialog`, `confirmation_dialog`, `dialog_actions` (Enter = primary, Esc = secondary; wire `escape_pressed()` and `dialog_confirm_pressed()` only while the dialog is open).
- **`modal_overlay_maybe(base, Option<dialog>, ..)`**, not `if open { modal_overlay(..) } else { base }`: the base keeps its stack slot, so its scroll, focus and input survive the dialog. Under an open dialog, Tab and Shift+Tab loop inside it and the base gets no key and offers no Tab stop (a side sheet under a confirmation included). The base's menus, popovers and tooltips are hidden while it is open; one left open shows again when it closes. Opened from the keyboard, the dialog's first control takes the focus; opened with a click, nothing does (no ring for a click) until the first Tab enters it. On close the control that had the focus gets it back by itself (by its id if no other control shares it, else by rank) and scrolls into view, unless the app focused something else; give the opener a unique id when the page can change under the dialog.
- **Dialog and veil options (opt-in; the defaults draw what `modal_overlay_maybe` and `dialog_panel` draw).** `modal_overlay_maybe_with(base, dialog, on_dismiss, ModalOptions { veil, keep_backdrop_alpha }, theme)`: `Veil::None` (default: no visual layer, the page behind a dialog is never blurred, greyed or darkened; a transparent layer still takes presses outside the dialog, dismissing, and the pointer; keyboard and Tab stay trapped), `Veil::Glass` (a glass veil, the small look's) or `Veil::Blur` (`theme.dialog_veil_glass()`: the small veil's tone with the dialog material's blur). `dialog_panel_with(content, width, DialogOptions { material, keep_backdrop_alpha }, theme)` (and `confirmation_dialog_panel_with`): `DialogMaterial::Small` (default, `Role::Dialog`) or `DialogMaterial::Named` (`theme.dialog_glass()`, the fixed dialog material, in-app shader only). `Blur` and `Named` always keep the backdrop's alpha (`GlassPreset::keep_backdrop_alpha`: over a translucent window the glass keeps the window's transparency instead of painting it opaque); the flag forces it on `Veil::Glass` and `DialogMaterial::Small`. Use a veil and a panel that both keep it (`ModalOptions::with_veil`, `DialogOptions::named()`). Side sheets keep `Role::Dialog`.
- `action_bar` (a pinned footer on real glass), `caption_actions_bar` (one line, then two, then stacked), `side_sheet`, `tooltip`, `tooltip_rich(content, &RichTooltip::new(title).detail(..), position, theme)` (a title over a quieter second line; `RichTooltip::spoken()` is both lines as one string for a screen reader), `info_tooltip`, `disclosure(_group)` (state owned by the caller).
- **A sheet that asks for text opens in its field.** A dialog already focuses its first text field; a `side_sheet` does only with `SideSheetOptions { focus_first_field: true, .. }` (each opening, a focus the app gave left alone, cleared on close). A `popover_panel` focuses its first control.
- **`Popover`**: hover or click trigger, or controlled (`Popover::open(is_open, on_open_change)`) for content that captures events it must not be closed over; `PopoverTrigger::Manual` opens and closes only as the caller says, a press on the anchor going to the anchor alone (a field keeps its press and focus). `menu_button(trigger, items, label, theme)` builds on it; at most one popover panel is open at a time.
- **Floating panels.** `popover_panel(trigger, content, is_open, on_open_change, PanelOptions { align, width }, theme)` + `panel_footer(..)`: a menu-like form (filters, view options), keyboard-modal, Tab kept inside, Escape closes, the first control focused on opening. `results_panel(field, content, is_open, on_dismiss, PanelOptions, theme)` is the same panel under a field for a search's live results, on `PopoverTrigger::Manual`: the focus stays in the field and typing goes on there; give it `search_field_with_keys` and keep the highlighted result in the app: Up/Down move it with `next_result(current, count, forward)` (wrapping), Enter opens it, Escape or a press outside sends `on_dismiss`. Its rows are no Tab stops (`SearchResultOptions::highlighted` draws the one the keys point to).

## Data display

- **One cut line.** `primitives::text_ellipsis(text, theme)` with `.size`, `.font`, `.color`, `.cut(Cut::End | Cut::Middle)`, `.width(Length)` (`Fill` by default; `Shrink` is as wide as the text, cut only past its room), `.line_height(f32)` (1.3 by default, 1.0 for a label packed under an icon) and `.tooltip_when_cut()`: one line cut with "…" to the width it gets, measured with the real font, on whole graphemes. Operations see the whole text. Never cut text by a character count.
- **A field that shows a cut value.** `primitives::text_field_cut(placeholder, value, Cut::Middle, on_change, theme)`: a long value (a path) shows cut with "…" while the field has no focus and whole while it is edited; a click lands the caret on the same letters. Editing always sees the whole value.
- **A row that shares its room.** `primitives::share_row()` with `.lead(text, min)`, `.give_way(field, min, max)` (`max` may be `f32::INFINITY`), `.fill(..)` and `.push(..)`: the field narrows first so the lead stays whole, then the lead is cut down to `min` and the field gets its room back (a toolbar's title and search field). A label that must never be cut (a setting's label beside its menu) is `.lead_wrapping(label, its_one_line, column, max_share)`: it takes its `column` of the row while its line fits there (so it lines up with the rows around it), keeps a longer line up to `max_share` with the menu at its narrowest, and wraps in its column past that. `.push` is for `Shrink` or fixed-width children only. The lead must cut itself, so make it a `text_ellipsis` with `Length::Shrink`. `primitives::line_width(text, font, size)` measures one line like the renderer draws it.
- **App card.** `app_card(AppCardContent { icon, title, summary, badges, trailing }, AppCardOptions { layout: Tile | Row, dimmed, highlighted, id }, on_press, theme)`: the press area is a button under the content and the trailing control sits above it, never inside. A tile is one Tab stop (give its trailing control `tab_stop: false`), a row two. Fixed-height one-line slots cut with "…", so `app_card_skeleton(layout, phase, theme)` is exactly the card's size. A tile fills its width: on a shelf give it `Sizing::app_card_tile_width`.
- **Tab off screen.** `FocusDirection::task(&theme)` (the task an app returns on `components::navigation()`'s Tab) scrolls every scrollable holding the newly focused widget just enough to show it (on both axes, with `spacing().sm` around it; nested scrollables on one axis are only approximated); arrows in a grid need `reflow_grid_with_focus` or `tile_grid_with_focus` plus `scroll_into_view`, since a widget cannot start a task. To show a widget without moving the focus (an inline form a list just opened), return `components::scroll_to_show(id, &theme)`: it moves every scrollable holding the widget, and runs again at most twice if the widget is not in the tree (with no promise of a new layout in between).
- **Scroll position.** `scroll_offset(id, |Option<AbsoluteOffset>| Message)` reads where a start-anchored scrollable is (`None` when the id is not on screen); keep it in a history entry and restore it with `iced::widget::operation::scroll_to(id, offset)` when the page is shown again. To follow it live (a grid that loads only what is in view), `themed_scrollable_with_id_on_scroll(content, id, |Viewport| Message, theme)` publishes the viewport each time it scrolls; iced publishes nothing while the content fits, nor for a bare `scroll_to`.
- **Reflow grid.** `reflow_grid(items, ReflowGridOptions { min_item_width, max_columns, spacing }, theme)`: any elements in as many columns as the width allows, counted on every layout (the column maths is shared with `tile_grid`). No Tab stop of its own; arrows move the focus between items, and `reflow_grid_with_focus` reports the focused item's bounds: hand them to `scroll_into_view(scrollable_id, bounds, theme)` so the focus never leaves the screen. Items need a `Shrink` or fixed height. Use it for any grid of your own elements (app cards); `tile_grid` only for a picker of selectable tiles (wallpapers, palette variants), which draws the frame, selection ring and caption itself.
- **Shelf.** `shelf_keys(content, theme)` around a band's horizontal scrollable: Left and Right go where Shift+Tab and Tab would, never out of the band nor round it, and the band scrolls to show the focus. Every item stays a Tab stop; an item that uses an arrow itself (a text field) keeps it.
- **Remote image.** `remote_image(&RemoteImageState::{Loading, Loaded(handle), Failed}, RemoteImageOptions { aspect_ratio, fit, radius, on_retry, description }, phase, theme)` and `_with_labels`: one shape in every state (`internal::aspect`), so the page never moves. No network inside: the caller decodes and keeps the handle. No fade from placeholder to picture.
- **Gallery.** `gallery(&items, GalleryOptions { id, thumbnail_width, aspect_ratio }, on_open, phase, theme)` is the strip of `remote_image` thumbnails; `gallery_viewer(&items, &state, on_step, on_close, phase, theme) -> Option<Element>` (and `_with_labels`) is the full-size view on a 16:9 stage, `None` while closed, handed to the app's `modal_overlay_maybe` like any dialog. Left/Right step (no wrap, disabled at the ends), Escape closes, Tab stays inside; on close the app returns `focus_into_view(gallery_thumbnail_id(id, index), &theme)`. The app keeps `GalleryState`, applies `stepped`, and `clamped(count)` whenever the list changes. Never auto-advances.
- **Hero.** `hero(slides: Vec<HeroSlide { image, title, subtitle, action }>, current, on_select, phase, theme)` and `_with_labels` (`HeroLabels { previous, next, position }`): the caller owns `current`, nothing advances by itself. One slide has no arrows and no dots; several get arrows on the sides (disabled at the ends, no wrap) and dots below, one Tab stop that Left/Right move. The text sits on a `Regular` panel, never on the picture. Slides are laid out at the tallest one's size and slide in (`motion().duration_slow_ms`, ease-out), cutting under reduce motion; only the current slide takes events and focus.
- **Tile marks.** `GridTile::new(..).with_marker(TileMarker::new(TileMarkerKind::DynamicAppearance | DynamicTime | DynamicSolar | Slideshow, label))` (`Dynamic` when the sort is not known): the grid draws the sort's glyph in the preview's top right corner on an opaque round ground, the label as its tooltip; a mark never changes a tile's size.
- **Slideshow preview.** `slideshow_preview(&handles, current, SlideshowPreviewOptions { height }, theme)`: a mosaic, the current picture large, the next two beside it and "+N" for the rest. No timer inside: the caller gives the picture, from its own clock and only while it shows. No picture: an empty well.
- **Source badge.** `source_badge(label, Option<BadgeIcon::{Glyph, Image}>, theme)` and `_with_tooltip`: a hairline outline (`border_emphasis`, no fill) for what a card or row states about itself (a source, a size); the label is required and cut with "…" past `Sizing::source_badge_max_width`. Not focusable. `badge` stays the semantic status pill.
- **Item icon.** `ItemIcon::{Glyph(icon), Tile { icon, tint }, Initial(name)}` (an `IconName` converts into `Glyph`) is what a rail entry, a category card, a page chip and a search result take: a glyph, a glyph on `tint::tile_colors(tint)`, or `app_icon_fallback`'s initial; `item_icon(&icon, glyph, theme)` and `item_icon_side` draw and measure it. A third party's glyph on its name's colour is `Tile { icon, tint: app_icon_fill(name, theme) }`.
- **Category card.** `category_card(icon, title, description: Option<&str>, meta, CategoryCardOptions { badge, highlighted }, on_press, theme)`: one category of a top level in a `reflow_grid`, one press area and one Tab stop, the title cut last so the badge keeps its room, `highlighted` drawing the hover fill without a pointer (QA captures), the description one line cut with "…" (`None` keeps the line), so every card is `category_card_height(theme)` tall; `reflow_grid_columns(width, options, theme)` gives the columns for working out how many rows fit.
- **Page links.** `page_chip(icon, label, detail, on_press, theme)` (a recent page, one Tab stop) and `search_result_row(icon, title, path, SearchResultOptions { badge, active, highlighted }, on_press, theme)` (a result with where it lives on a caption line, both cut with "…", the nav fill when open, the hover fill when the keyboard points to it).
- `stat_card`, `device_card`, `list_card`, `key_value(_wrap, _mono, _vertical)`, `badge`, `status_indicator`, `empty_state(_framed)`.
- `avatar`, `avatar_image(photo: Option<Handle>, ..)`: build an image `Handle` once and keep it in state; one built in `view()` gets a new id and re-uploads every frame. `image_cropper` with caller-kept `ImageCrop`.
- **`app_icon_fallback(name, size, theme)` / `app_icon_loading(size, theme)`**: the name's first letter-or-digit grapheme, upper-cased, in `text_on_accent` on one of `tokens::APP_ICON_HUES` picked by an FNV-1a hash of the trimmed, lower-cased name, darkened to the theme's contrast target; a name without one gets the app glyph on a neutral tile. Clip a real icon to `tokens::app_icon_radius(size)`. Never change the hash or the hue order: every app would change color.
- `qr_code` (always black on white, to stay scannable), `signal_bars`, `ethernet_glyph`, `spinner`, `spinner_animated` (driven by `spinner_ticks()`, subscribed only while one is on screen).
- `stage_ring(done, total: Option<u32>, theme)` (`.tone(StageTone)`, `.size`, `.phase`, `.pulse`, `.label`, `.center`): a ring with one segment per stage (6 degrees apart, 3 below 64 px; one filled arc past 24 stages), `total` `None` or `Some(0)` a 30 % arc turning with `phase` (parked at the top under reduce motion); the newest segment pulses over `PULSE_DURATION` (200 ms) by a `pulse` 0..1 the caller drives, none under reduce motion; reads "Step 4 of 8" / "3 presses" / "Done" through `Operation::text` (pass `.label` translated). `StageTone::color(theme)` tints the glyph. The tones draw in `accent_graphic`/`warning_strong`/`danger_strong`/`success_strong` (>= 3:1 as a graphic on the opaque Base surface; plain `accent` in dark and `warning`/`success` in light are under it), never in text or buttons. On the Indicators page and the Fingerprint page (`--variant 11|21|31` shows one section of it: frames, demo, mock).

## Appearance

The model, its `appearance.json` five-tier cascade, glass presets and day/night math live in the iced-free `hyprnux-appearance` crate (see its README for the contract); this crate re-exports them under `appearance::*`/`glass::*` and bridges colors (`appearance::to_rgba`/`from_rgba`).

- **Live reload.** `appearance::subscription()` shares one inotify watch over the cascade files and the wallpaper palette, follows each file from the deepest existing folder, never reacts to an open or a read, and reloads once per burst.
- **Automatic theme** is a day/night schedule (`appearance::daynight`, `themeSchedule`), not the portal: the subscription's thread sleeps on a realtime timerfd armed at the next transition (fires right after a resume) plus the watch.
- **Overrides on top** (the showcase's CLI flags, its sidebar toggles): CLI (only when passed) > session > user > system > default, through `appearance::resolve_override`. Re-apply everything after each reload; never mutate the theme around the cascade.
- **Contrast score write-back** (`publish_contrast`) writes only when the ratio or verdict changed, or it would loop with the watcher.
- **Wallpaper color scheme.** With `colorScheme.source = wallpaper` and a palette loaded (written by `hyprnux-palette`, read here), the accent family follows Material You roles; glass stays neutral.

## Glass

Three mechanisms; pick by what the surface must show.

- **Compositor item glass** (`components::glass_item`, through `primitives::glass_panel`/`glass_pill`): a `wl_subsurface` hyprglass blurs, the look reference. Falls back to the in-app shader until a host connects (`subsurface::attach` once at window open) or when an in-app overlay covers it (`internal::subsurface::occluder` marks overlays; a covered item is parked off-screen, not torn down). hyprglass draws every item as a capsule with one global material, so a caller skips its own border on that path (`compositor_glass_active()`). `glass_item_with_hints` sends a preset name and shape through `hyprglass_item_v1` when the plugin offers it; every hint is a no-op otherwise.
- **In-app backdrop glass** (`primitives::app_glass_panel`, `internal::glass_backdrop`): samples the app's own drawn frame. For anything that floats over this window's content: menus, dialogs, sheets, scrims. Its `label` only names it: each widget instance keys its own scratch textures, freed when it leaves the view.
- **Screencopy glass** (`glass_surface`, `glass_bubble`, `internal::liquid_glass`): captures the screen behind the widget; showcase only today.
  - Size the capture buffer from the frame the compositor announces, never from the region: libwayshot's ext-image-copy path returns the whole output, and a smaller memfd kills the connection (`wl_shm_pool` error, black glass). `capture_region` crops the region itself, reads the pixel format and refuses unknown ones. `libwayshot` is pinned exactly: a patch release once swapped two arguments.
  - The window's position comes from `hyprland::get_window_position`: a tiled window's is kept until a Hyprland event, a resize, our drag or the pointer entering/leaving; a floating window's is asked every frame, since Hyprland reports no move, until the hyprglass plugin's `hyprglass>>geometry` line (one per move) has been seen once, then kept too. A tiled window swapped by key with a same-size neighbour, pointer elsewhere, keeps its old backdrop until the next event.
- **Looks** (`glass::looks`, in `hyprnux-appearance`). Apps read the `glass` section as looks (`Appearance::glass_looks`; a preset-model section is migrated in memory): `theme.glass(role)` (cached) draws `Window` from the `apps` slot's look for this app (`glass.apps[app_id]`, `set_app_id`), `Item`, `Dialog` and `Scrim` from the `small` slot's look, `Panel`/`Notification` from the `shell` slot's, and `Menu` from the fixed menu material. The fixed dialog material (`glass::dialog_material`, `looks.json`'s `dialog`: `hyprnux-small` with panel optics) is no look and no role: `theme.dialog_glass()`/`dialog_veil_glass()` (cached) draw it with `Appearance::glass_dialog` (appearance.json's `glass.dialog`) laid over it field by field. `GlassPreset::from_material` is the one unit conversion into the shader's terms. Compositor names follow the shell's generator, `hx-<look>-<role>` with `hyprnux` for the slot's default look: `hyprland::signal_app_glass_preset` tags every window `hyprglass_preset_hx-<look>-window`; glass-item hints send `HX_MENU_PRESET` (`hx-hyprnux-menu`), `hx_dialog_preset` and `hx_scrim_preset`. The preset model is data only: `builtins.json`, which the migration reads. The showcase's Glass Presets bench (`--glass-preset-all`) draws each built-in look in the `small` slot.

## Fonts

The whole DM Sans family (nine weights, Thin 100 to Black 900, upright and italic) and JetBrains Mono (400) are vendored static instances, generated by `scripts/gen-dm-sans.py`; `fonts::EMBEDDED` lists every face. An app passes each entry to its application builder's `.font(..)` in a loop so every face is there before the first frame (a layer-shell app does the same on its builder); `fonts::load_fonts()` loads the same list as a task, a few frames late. `fonts::family`, `installed_families` and `available_weights` take the font system's write lock: update/apply time only, never in `view()`. `theme.set_fonts` caches each role's available weights so `font_at_weight` picks the nearest real face (CSS weight matching); handing cosmic-text a missing weight silently swaps the family.

## App menus

An app describes its menus as an `AppMenu` rebuilt from state like a view and places `AppMenus::view(&menu, theme)` where the bar goes; `app_menu::attach(window_id)` once, `app_menu::subscription()`, both into `AppMenus::update`. The menus show in the window when `showAppMenus` is on or no global bar takes them; otherwise a thread serves them as `com.canonical.dbusmenu` and announces them through `org_kde_kwin_appmenu`. Ids are stable per label path. See the security rule above.

## Hyprland

- `hyprland::signal_theme` / `signal_app_glass_preset` tag the window for hyprglass (remove-then-add, idempotent; Lua and classic dialects).
- `window_control::dispatch(action, handle)` runs off the render thread with argv from the pure `command_for`; `events()` reads the event socket on its own thread and reconnects.
- `has_compositor_blur()` probes `hyprctl plugin list` for hyprglass; `window_rounding()` reads `decoration:rounding` once.
- Under a Lua config, the classic `hyprctl dispatch` line is silently re-parsed as Lua and does nothing: use `hyprctl repl "return hl.dispatch(hl.dsp.window.<fn>({window='address:0x…', ..}))"`.

## iced 0.14 traps

- `Button` places its content at the padding box's top-left; `container(..).center_x(Length::Fixed(d))` both sizes the container to `d` and centers the child. Text icons need `line_height(Relative(1.0))` to center optically.
- `Subscription::map`/`filter_map` panic at runtime on a capturing closure (`check_zero_sized`): return `Subscription<()>`/`<Instant>` and map with a plain constructor.
- An event a widget leaves uncaptured is replayed against the base tree at the cursor: a click that closes a popover must capture, or it also fires what's underneath.
- `renderer.with_layer` doesn't intersect the parent clip (clip each layer to `bounds ∩ viewport`); a scrollable hands its content a translated cursor but the raw event.
- `Frame::fill_text` always composites above the frame's fills; fade text by re-drawing it in narrower clips, not with a gradient over it.
- MSAA drops canvas meshes when two canvases paint in one frame: apps set `.antialiasing(false)`.
- A compositor-driven resize can lag ~1.5 s on Wayland (winit paces redraws on frame callbacks; winit#2609, iced#2750). Don't re-apply sizes from app code.

## Showcase

```bash
cargo run --example showcase
cargo run --example showcase -- --page tokens --theme light --roundness 0 --contrast
```

One page per component family; the sidebar footer toggles theme, blur, glass, glass intensity, contrast and legibility live. Flags are parsed in `examples/showcase/cli.rs` before iced starts (an unknown flag prints usage and exits 2); the main ones: `--page`, `--theme`, `--glass`, `--blur`, `--roundness`, `--contrast`, `--text-legibility`, `--size`, `--nav`, `--composition`, `--chrome-style`, `--chrome-side`, `--window-theme`, `--page-scroll`, `--qa-redraw-every-frame`. `--variant N` picks a page's pending alternative (numbers mean different things per page; each page's doc says which), `--variant dot=|etch=|floor=` set theme-wide candidates.

Take screenshots for a review on a spare (for example headless) output, and never while the desktop is locked (`hyprctl locked`: the lock screen covers every output). Close the test windows by their address afterwards and put the output's scale back.

## Build and consumers

```bash
cargo build -p hyprnux-ui
cargo test -p hyprnux-ui
RUSTDOCFLAGS="-D warnings" cargo doc -p hyprnux-ui --no-deps --document-private-items
cargo run --example showcase
```

- **Dependencies of note:** `iced` 0.14 (`advanced`, `canvas`, `image-without-codecs`, `qr_code`, `svg`, `wayland`, `wgpu`); the `image` crate for PNG/JPEG/WebP only; `libwayshot` (pinned exactly); `wayland-client`/`-backend`/`-protocols` pinned to the versions winit resolves; `zbus` and `wayland-protocols-plasma` for app menus; `unicode-segmentation` for graphemes.
- **Consumers:** `hyprnux-settings`, `hyprnux-store`, `hyprnux-droplet-gui`, `hyprnux-assistant` (layer shell: theme and fonts, no window chrome), `tools/design-tokens`. Each `Cargo.lock` lists this crate's dependencies: a new one updates them all.
