//! Showcase QA flags, parsed from `std::env::args()` before iced runs.
//!
//! `cargo run --example showcase -- --page window-chrome --theme light \
//!   --glass off --blur off --variant 2 --roundness 0 --contrast \
//!   --glass-tint frosted --size 1400x900`

use hyprnux_ui::appearance::parse_hex_color;
use hyprnux_ui::components::{
    ChromeStyle, KeycapsStyle, NavStyle, ShellComposition, WindowControlsSide,
};
use hyprnux_ui::primitives::{NumberInputStyle, TimeFieldSegmentArg, TimeFieldStyle};
use hyprnux_ui::theme::{
    GlassIntensity, HeadingEtch, MenuMaterial, OverlayGlass, TextLegibility, TitleScaling,
};

use crate::pages::fonts::{PickerRowsArg, TextSizeControl};
use crate::Page;

#[derive(Debug, Clone)]
pub struct CliArgs {
    pub page: Option<Page>,
    pub theme_dark: Option<bool>,
    /// `--window-theme dark|light` — starts with this window's own theme
    /// over the desktop's (`HyprnuxTheme::set_window_theme`), as
    /// the light/dark switch sets it, so its "System theme" state can be
    /// shot. `--theme` is a QA override instead, never shown as one.
    pub window_theme: Option<bool>,
    pub glass: Option<bool>,
    pub blur: Option<bool>,
    pub variant: u8,
    /// `HyprnuxTheme::set_roundness` override. `None` keeps whatever the
    /// `Appearance` cascade resolved (`roundness`, default `1.0`) — an
    /// `Option`, so an unset flag never overwrites a config-set roundness on
    /// an `AppearanceChanged` reload (see `resolve_and_apply`).
    pub roundness: Option<f32>,
    /// Forces `HyprnuxTheme::set_increase_contrast` — `None` (the flag was
    /// never passed) falls through to the session override, then the
    /// `Appearance` cascade (`increase_contrast`).
    pub contrast: Option<bool>,
    /// `HyprnuxTheme::set_glass_intensity` override. `None` keeps the
    /// theme's own default (`GlassIntensity::default()`, `Regular`).
    pub glass_tint: Option<GlassIntensity>,
    /// Forces `HyprnuxTheme::set_reduce_transparency(true)` — the Opaque
    /// fallback table, regardless of blur/glass capability. `None` (the
    /// flag was never passed) leaves the cascade's `reduceTransparency`
    /// in effect (applied by `apply_appearance`); there is no session
    /// counterpart for this axis.
    pub opaque: Option<bool>,
    pub size: Option<(f32, f32)>,
    /// `HyprnuxTheme::set_nav_style` override — which element occupies the
    /// showcase's real shell's sidebar/rail slot (see
    /// `components::layout::NavStyle`). `None` keeps whatever the
    /// `Appearance` cascade resolved (`navigation_style`, default
    /// `Sidebar`) — a decided, user-selectable setting (see `hyprnux-ui`'s
    /// CONTRIBUTING.md, "Layout and shell").
    pub nav: Option<NavStyle>,
    /// `HyprnuxTheme::set_shell_composition` override — see
    /// [`ShellComposition`]. `None` keeps whatever the `Appearance`
    /// cascade resolved (`shell_composition`, default `Flush`) — a
    /// decided, user-selectable setting (see `hyprnux-ui`'s CONTRIBUTING.md,
    /// "Layout and shell").
    pub composition: Option<ShellComposition>,
    /// `HyprnuxTheme::set_chrome_style` override — see
    /// `components::window_chrome::ChromeStyle`. `None` keeps whatever the
    /// `Appearance` cascade resolved (`window_controls_style`, default
    /// `Handle`).
    pub chrome_style: Option<ChromeStyle>,
    /// `--chrome-side left|center|right` —
    /// `HyprnuxTheme::set_chrome_side` override. `None` keeps the
    /// cascade's `window_controls_side`.
    pub chrome_side: Option<WindowControlsSide>,
    /// `--super-key text|command|hyprnux|tux|window-glyph` —
    /// `HyprnuxTheme::set_super_key_style` override. `None` keeps
    /// the cascade's `super_key_style`.
    pub super_key: Option<hyprnux_ui::appearance::SuperKeyStyle>,
    /// `--secondary-button flat|raised|glass` — a
    /// `HyprnuxTheme::set_secondary_button_style` override. `None` keeps
    /// the cascade's `secondary_button_style`; the Buttons page's selector
    /// sets it too.
    pub secondary_button: Option<hyprnux_ui::appearance::SecondaryButtonStyle>,
    /// `--show-title on|off` — `HyprnuxTheme::set_show_window_title`
    /// override. `None` keeps the cascade's `show_window_title`.
    pub show_title: Option<bool>,
    /// `--app-menus window|bar` — `HyprnuxTheme::set_show_app_menus`
    /// override. `None` keeps the cascade's `show_app_menus`.
    pub app_menus: Option<bool>,
    /// `--scroll-offset N` — scrolls the Liquid Glass page's backdrop-glass
    /// demo scrollable to `N` logical pixels on startup, so a scrolled
    /// state can be screenshotted without a live pointer/drag.
    pub scroll_offset: f32,
    /// `--page-scroll N` — QA only: scrolls the current page itself
    /// (any page but the wide Layout page) to `N` logical pixels on startup,
    /// the same retried way as `--scroll-offset`, for a bench shot of a
    /// control below the fold.
    pub page_scroll: f32,
    /// `--search-text <TEXT>` — QA only: starts the Inputs page's
    /// search field with this text, so its clear `×` is showing (and
    /// focusable) without typing.
    pub search_text: Option<String>,
    /// `--clip-offset N` — how far (logical px) the Glass Items page's
    /// scroll-clip demo capsule is pushed down past its clipping viewport's
    /// bottom edge, so a *partially cropped* `glass_item` can be
    /// screenshotted deterministically, with no live scroll
    /// input needed. `None` (the flag was never passed) uses the page's own
    /// default — already half-clipped, so `--page glass-items` alone shows
    /// the feature with no flag at all; pass this to dial in an exact crop
    /// amount for a bench shot (`0` = fully visible, flush with the
    /// viewport's top; the capsule's own height = fully clipped/invisible).
    pub clip_offset: Option<f32>,
    /// `--qa-close-after N` — N seconds after startup, fires the window
    /// chrome's own Close action (`ChromeAction::Close`, the same message
    /// the title bar's close button sends), so a bench can check that the
    /// in-app close path ends the process without any input injection.
    /// `None` (the flag was never passed) never closes.
    pub qa_close_after: Option<u64>,
    /// `--qa-redraw-every-frame` — repaints on every compositor frame
    /// (`iced::window::frames()`, no timer) on any page, so a bench can
    /// measure what one frame costs without moving the cursor.
    pub qa_redraw_every_frame: bool,
    /// `--variant floor=55|75` — the light-mode window
    /// glass never below that alpha (`HyprnuxTheme::set_light_glass_floor`).
    pub light_glass_floor: Option<f32>,
    /// `--open-menu` — the Glass Items page's `menu_button` demo starts
    /// with its menu already open (`components::menu_button_opened`,
    /// `Popover::force_open`), overlapping a `glass_item` beside it, so the
    /// compositor z-order fix (a later-drawn glass item stacks above an
    /// earlier one) can be screenshotted without a live click.
    pub open_menu: bool,
    /// `--hover-rail <index>` — the Settings Domains mockup: the rail item at that
    /// index (0 the grid entry, then the domains in rail order) shows its tooltip as if
    /// hovered, for captures.
    pub hover_rail: Option<usize>,
    /// `--open-select` — the Form Controls page's "Over busy content"
    /// select demo starts with its dropdown already open
    /// (`primitives::pick_list_opened`, `Popover::force_open`), the same
    /// convention as `--open-menu` above, for a deterministic legibility
    /// screenshot with no live click needed.
    pub open_select: bool,
    /// `--action-bar-scrolled` — the Data Display page's action-bar demo
    /// starts scrolled to its end (its scrollable anchored to the bottom),
    /// so a capture shows
    /// the last row resting right above the floating bar with no live
    /// scroll needed.
    pub action_bar_scrolled: bool,
    /// `--open-modal` — starts the Feedback page's `modal_overlay` demo
    /// already open (`Message::ShowModalDemo`), so the modal (over the
    /// page's own "busy" alert/dialog/disclosure sections) can be
    /// screenshotted deterministically, with no live click needed — same
    /// convention as `--open-menu` above.
    pub open_modal: bool,
    /// `--open-dialog` — starts the full-window `confirmation_dialog` demo
    /// already open (`Message::ShowDialog`), for a screenshot with no live
    /// click, like `--open-modal`.
    pub open_dialog: bool,
    /// `--dialog-veil none|blur` — the Feedback page's `modal_overlay` demo (only) draws its
    /// panel in the fixed dialog material (`DialogMaterial::Named`) over no veil
    /// (`Veil::None`) or a veil that blurs (`Veil::Blur`), both keeping a translucent window's
    /// transparency. Unset, the demo draws the default: no veil and the small-look panel. A flag of
    /// its own: `--variant 1|2` already picks that page's dialog action style.
    pub dialog_veil: Option<hyprnux_ui::components::Veil>,
    /// `--open-viewer N` — the Media page's gallery starts with its viewer
    /// open on picture N.
    pub open_viewer: Option<usize>,
    /// `--hero-slide N` — the Media page's five-slide hero starts on slide
    /// N, so a board shows both arrows and a middle dot.
    pub hero_slide: Option<usize>,
    /// `--skeleton-phase X` (0 to 1) — every skeleton holds this phase
    /// instead of moving, so a board shows the sweeping band at
    /// a known place.
    pub skeleton_phase: Option<f32>,
    /// `--open-panel` — starts the Feedback page's `popover_panel` demo
    /// open.
    pub open_panel: bool,
    /// `--panel-on` — the demo panel's two switches start on, so its
    /// Filters trigger shows its count and tint.
    pub panel_on: bool,
    /// `--sort-choice N` — the Selection page's sort menu starts on order
    /// `N` (`pages::selection::SORTS`; 0 is the default).
    pub sort_choice: Option<usize>,
    /// `--open-sort` — the sort menu starts open (`menu_button_opened`).
    pub open_sort: bool,
    /// `--open-side-sheet` — starts the Feedback page's `side_sheet` demo
    /// already open, fully slid in on the very first frame (the widget's
    /// first-frame-open rule: no slide-in at startup).
    pub open_side_sheet: bool,
    /// `--side-sheet-material opaque|glass` — the demo sheet's fill
    /// (`glass` is the A/B experiment).
    pub side_sheet_glass: bool,
    /// `--side-sheet-scrim` — the demo sheet dims the page behind it.
    pub side_sheet_scrim: bool,
    /// `--side-sheet-style flush|inspector|drawer` — the demo sheet's
    /// `SheetStyle` (default `flush`, today's look).
    pub side_sheet_style: hyprnux_ui::components::SheetStyle,
    /// `HyprnuxTheme::set_text_legibility` override — see
    /// `tokens::colors::TextLegibility`. `None` keeps whatever the `Appearance` cascade resolved
    /// (`text_legibility`, default `Standard` — today's shipped look).
    pub text_legibility: Option<TextLegibility>,
    /// `HyprnuxTheme::set_menu_material` override — see [`MenuMaterial`]'s
    /// doc (the `primitives::pick_list`/`components::menu_button` panel
    /// material, with two candidates to compare: "regular frost" (`1`) and
    /// "thick frost" (`2`)). `None` keeps the theme's own default
    /// (`MenuMaterial::default()`, `Regular`).
    pub menu_material: Option<MenuMaterial>,
    /// `HyprnuxTheme::set_accent` override (`"#rrggbb"`) — see
    /// `tokens::accent`/`Appearance::accent_color`. `None` (the flag was
    /// never passed) falls through to the session override, then the
    /// `Appearance` cascade (`accentColor`) — same CLI > session > cascade
    /// precedence as every other axis here (`ShowcaseApp::resolve_and_apply`).
    pub accent: Option<String>,
    /// `--surface-format fp16|8bit|10bit` — sets `HYPRNUX_SURFACE_FORMAT`
    /// before iced starts (same pattern `main` already uses for
    /// `WAYLAND_APP_ID`), overriding which swapchain format
    /// `vendor/iced_wgpu-0.14.0/src/window/compositor.rs`'s
    /// `Compositor::request` negotiates for the main window — see that
    /// module's `surface_format_mode` doc and `PATCH.md`'s "Surface format
    /// modes" for the A/B this exists to support (this repo's HDR panel
    /// defaults to `fp16`/`Rgba16Float`, which Hyprland treats as linear and
    /// double-encodes already-sRGB-encoded `iced` colors on top of). `None`
    /// (the flag was never passed) leaves the env var unset, i.e. today's
    /// default behavior.
    pub surface_format: Option<SurfaceFormat>,
    /// `--number-style 1|2|3` — the Form Controls page's `number_input`
    /// demos render at this `NumberInputStyle` instead of the default
    /// (`Inline`, `1`) — see that enum's doc for what `2`/`3` (`MacOs`/
    /// `Ios`) look like. `None` (the flag was never passed) uses
    /// `NumberInputStyle::default()`.
    pub number_style: Option<NumberInputStyle>,
    /// `--keycaps-style 1|2|3` — the Shortcuts page's `components::keycaps`
    /// demos render at this `KeycapsStyle` instead of the default
    /// (`Outlined`, `1`) — see that enum's doc for what `2`/`3`
    /// (`Raised`/`Inline`) look like. `None` (the flag was never passed)
    /// uses `KeycapsStyle::default()`.
    pub keycaps_style: Option<KeycapsStyle>,
    /// `--text-scale F` — `Appearance::fonts.scale` override (`FontPrefs`'s
    /// `0.9..=2.0`-clamped scale factor). `None` keeps whatever the
    /// `Appearance` cascade resolved (`textScale`, default `1.0`) — same
    /// CLI > session > cascade precedence as every other axis here.
    pub text_scale: Option<f32>,
    /// `--font <family>` — `Appearance::fonts.family` override (KDE
    /// "General" — the text family; see `FontPrefs::family`'s doc). `None`
    /// keeps whatever the cascade resolved (`fontFamily`, default
    /// `"DM Sans"`).
    pub font: Option<String>,
    /// `--font-mono <family>` — `Appearance::fonts.mono` override (KDE
    /// "Fixed width"). `None` keeps the cascade's `fontFamilyMono`
    /// (default `"JetBrains Mono"`).
    pub font_mono: Option<String>,
    /// `--font-small <family>` — `Appearance::fonts.small` override (KDE
    /// "Small" — caption/label-sized text). `None` keeps the cascade's
    /// `fontFamilySmall` (default `""`, meaning "same as `font`").
    pub font_small: Option<String>,
    /// `--font-menu <family>` — `Appearance::fonts.menu` override (KDE
    /// "Menu" — `menu_panel`/`menu_button`/context-menu rows). `None` keeps
    /// the cascade's `fontFamilyMenu` (default `""`).
    pub font_menu: Option<String>,
    /// `--font-window-title <family>` — `Appearance::fonts.window_title`
    /// override (KDE "Window title" — the in-app window-chrome title,
    /// `components::window_chrome`). `None` keeps the cascade's
    /// `fontFamilyWindowTitle` (default `""`).
    pub font_window_title: Option<String>,
    /// `--title-scaling additive|proportional` — `HyprnuxTheme::
    /// set_title_scaling` override (see [`TitleScaling`]'s doc for the two
    /// formulas). `None` keeps the theme's own default
    /// (`TitleScaling::default()`, `Additive`) — this is a design-system
    /// token, not an `Appearance` field, so there is no cascade layer to
    /// fall through to below the session override (see that type's doc).
    pub title_scaling: Option<TitleScaling>,
    /// `--text-size-control slider|segmented` — which control the Fonts
    /// page's "Taille du texte" row renders. `None` (the flag was never passed) uses
    /// `TextSizeControl::default()` (`Segmented`).
    pub text_size_control: Option<TextSizeControl>,
    /// `--text-size-value F` — seeds the Fonts page's own demo value (see
    /// `pages::fonts::FontsState`), for a deterministic bench capture at a
    /// known stop (e.g. `1.5`). `None` uses `1.0`.
    pub text_size_value: Option<f64>,
    /// `--picker-rows name|sample` — the Fonts page's two `option_picker`
    /// demos render at this row style. `None` (the flag was never passed) uses
    /// `PickerRowsArg::default()` (`Sample`).
    pub picker_rows: Option<PickerRowsArg>,
    /// `--picker-open` — the Fonts page's "Police du texte" picker starts
    /// already open (`OptionPickerState::open`, `Popover`'s controlled
    /// mode — see `components::option_picker`'s doc), the same convention
    /// as `--open-select`, for a deterministic capture with no live click
    /// needed. The "Police à largeur fixe" picker always starts closed —
    /// a single flag opening both would overlap two panels on top of
    /// each other.
    pub picker_open: bool,
    /// `--picker-query <text>` — pre-fills both Fonts page pickers' search
    /// box (`OptionPickerState::search`) — deterministic search-result
    /// captures with no live typing.
    pub picker_query: Option<String>,
    /// `--picker-sample <text>` — the sample line under each Fonts-page
    /// picker row (`OptionRowStyle::Sample`), to compare candidate phrases.
    pub picker_sample: Option<String>,
    /// `--picker-expanded` — both Fonts page pickers start with their
    /// "Toutes les polices…" collapsible group already expanded
    /// (`OptionPickerState::expanded`).
    pub picker_expanded: bool,
    /// `--picker-narrow` — pins the "Police à largeur fixe" picker to a
    /// 200px trigger/panel width (`option_picker`'s `Popover` matches its
    /// panel to the trigger's own width) instead of the section's full
    /// width, so `OptionRowStyle::Sample`'s label/sample lines reliably
    /// overflow their row regardless of the showcase window's own size —
    /// the right-edge text fade, deterministic to bench-capture without
    /// having to shrink the whole window.
    pub picker_narrow: bool,
    /// `--shortcut-recording` — the Shortcuts page's first row starts
    /// already recording (`components::shortcut_field`'s controlled
    /// `recording` prop — see `pages::shortcuts::ShortcutsState::new`), for
    /// a deterministic recording-mode screenshot with no live click needed
    /// — same convention as `--open-menu`/`--open-select` above.
    pub shortcut_recording: bool,
    /// `HyprnuxTheme::set_glass_look` override, a look name for every slot — `None` (the
    /// flag was never passed) keeps whatever the `Appearance` cascade resolved
    /// (`glass.slots`) — same CLI > cascade precedence as `--accent`, re-applied every
    /// `resolve_and_apply` so a live reload never silently drops it.
    pub glass_preset: Option<String>,
    /// `HyprnuxTheme::set_app_id` override — `None` (the flag was never
    /// passed) uses the showcase's own fixed app id
    /// (`"hyprnux-ui-showcase"`, matching `WAYLAND_APP_ID`) — see that
    /// method's doc for why an app calls it once rather than through the
    /// `Appearance` cascade (an app's identity isn't a user preference).
    pub app_id: Option<String>,
    /// `--glass-preset-all` — the Glass Presets page renders every built-in
    /// look's swatches side by side (a bench sheet for an A/B capture)
    /// instead of just the resolved ones — see `pages::glass_presets`'s doc.
    pub glass_preset_all: bool,
    /// Forces `HyprnuxTheme::set_reduce_motion(true)` — every
    /// `tokens::motion` duration resolves to `0` and `spinner_animated`
    /// renders `spinner`'s static glyph instead (see
    /// `HyprnuxTheme::reduce_motion`'s doc). `None` (the flag was never
    /// passed) leaves the cascade's `reduceMotion` in effect (applied by
    /// `apply_appearance`), same "CLI overrides the cascade, no session
    /// counterpart" shape as `--opaque`.
    pub reduce_motion: Option<bool>,
    /// `--window-glass-only` — `HyprnuxTheme::set_window_glass_only`: no
    /// tint on the window slab while the compositor glass is on.
    pub window_glass_only: bool,
    /// `--focus-index N` — focuses the `N`-th (0-indexed) keyboard-focusable
    /// control on the *whole rendered app* (not just the current page — see
    /// below) as soon as the app has finished loading its startup fonts
    /// (`hyprnux_ui::components::focus::focus_index`), with no live Tab
    /// press needed — the deterministic building block for a bench
    /// screenshot of the focus ring. `None` (the flag was never
    /// passed) leaves nothing focused at boot, today's behavior.
    ///
    /// **Indexing is whole-app, not per-page**: with the
    /// default `--nav sidebar`, the sidebar's stops come *before* any
    /// page's own content: one `nav_item` per page (`Page::all()`), then
    /// the bottom toggle row's five (`blur_toggle_item`/`glass_toggle_item`/
    /// `glass_intensity_item`/`contrast_toggle_item`/`text_legibility_item`
    /// — all real `button_with_icon`s; the trailing `theme_toggle` is a raw,
    /// unwrapped button and isn't one of them — see `main.rs`'s
    /// `bottom_items`). So a page's first stop is `Page::all().len() + 5`,
    /// and it moves whenever a page is added. Combine with `--page <slug>`
    /// to reach a specific page. A page caption that quotes an absolute
    /// number was counted with the sidebar of its day: take its offset from
    /// the page's first stop instead. `--nav rail` (or any open
    /// dialog/modal) changes the prefix and isn't accounted for here.
    pub focus_index: Option<usize>,
    /// `--daynight-now <ISO-8601 UTC>` — **QA only**. Makes
    /// `appearance::system_theme::one_shot`/`system_color_scheme_subscription`
    /// evaluate `ThemeMode::System`'s day/night schedule at this instant
    /// instead of the real clock, by setting the hidden `HYPRNUX_DAYNIGHT_NOW`
    /// env var before iced starts (same convention as
    /// `HYPRNUX_SURFACE_FORMAT`/`WAYLAND_APP_ID` in `main.rs`) — so a bench
    /// can screenshot both the dark-window and light-window resolution
    /// deterministically. `None` (the flag was never passed) uses the real
    /// clock, today's behavior. Validated eagerly here (via
    /// `hyprnux_ui::appearance::daynight::parse_iso8601_utc_to_unix`) so a
    /// malformed value fails fast with `usage()` rather than silently
    /// falling back to the real clock deep inside the library.
    pub daynight_now: Option<String>,
    /// `--menu-glass inapp|compositor` — `HyprnuxTheme::set_overlay_glass`
    /// override (see [`OverlayGlass`]'s doc, `tokens::glass` —
    /// experimental). `None` (the flag was never passed) keeps the
    /// theme's own default (`OverlayGlass::default()`, `InApp`). Combines
    /// with `--open-menu` (Glass Items), `--open-select` (Form Controls) and
    /// `--open-modal` (Feedback) — see each page's own doc for exactly which
    /// demo each flag opens.
    pub menu_glass: Option<OverlayGlass>,
    /// `--variant etch=0|1|2` — `HyprnuxTheme::set_heading_etch`:
    /// headings flat (0), with the 1px etch copy (1) or with
    /// it at half strength (2). `None` keeps the theme's default.
    pub heading_etch: Option<HeadingEtch>,
    /// `--variant dot=12|14|16` — `HyprnuxTheme::set_chrome_dot`:
    /// the window controls' dot diameter, the rest following it. `None`
    /// keeps the shipped 16.
    pub chrome_dot: Option<f32>,
    /// `--time-field-style 1|2|3` — the Form Controls page's "Time Field"
    /// section demos render at this `TimeFieldStyle` instead of the default
    /// (`Inline`, `1`) — see that enum's doc for what `2`/`3`
    /// (`Stepper`/`Segmented`) look like. `None` (the flag was never
    /// passed) uses `TimeFieldStyle::default()`.
    pub time_field_style: Option<TimeFieldStyle>,
    /// `--time-field-select hour|minute|ampm` — starts the "Time Field"
    /// section's first (24h) demo focused, with this segment selected
    /// (`hyprnux_ui::primitives::time_field_select`), so the selection
    /// highlight can be screenshotted with no live click/Tab needed — same
    /// `--focus-index`-style retry convention (see `ShowcaseApp::
    /// pending_time_field_select`). Combine with `--page form-controls`,
    /// the same requirement `--focus-index`'s own doc documents.
    pub time_field_select: Option<TimeFieldSegmentArg>,
    /// `--palette-file <PATH>` — **QA only**. Points
    /// `hyprnux_ui::appearance::palette::load_palette` at a fixture file
    /// (e.g. `examples/showcase/fixtures/palette-orange.json`) instead of
    /// the real `$XDG_STATE_HOME/hyprnux/palette.json`, by setting the
    /// hidden `HYPRNUX_PALETTE_FILE` env var before iced starts — same
    /// convention as `--daynight-now`/`HYPRNUX_DAYNIGHT_NOW` (see that
    /// field's doc). Passing this flag also forces
    /// `HyprnuxTheme::set_color_scheme`'s source to
    /// `ColorSchemeSource::Wallpaper` for the run (`ShowcaseApp::
    /// resolve_and_apply`), re-applied every reload like every other QA
    /// override here — without it, a fixture would load but never be read,
    /// since the cascade's own `colorScheme.source` defaults to `"accent"`.
    /// `None` (the flag was never passed) leaves both untouched: the real
    /// state file (if any) and the cascade's own `colorScheme.source`.
    pub palette_file: Option<String>,
    /// `--palette-variant <name>` — QA only. Preselects this tile in
    /// the Color Scheme page's `components::palette_variant_grid` demo, for
    /// a deterministic screenshot with no live click needed — same
    /// convention as `--open-menu`/`--open-select`. `None` (the flag was
    /// never passed) preselects whatever `colorScheme.variant` the cascade
    /// (or a loaded palette fixture) resolved to.
    pub palette_variant: Option<hyprnux_ui::appearance::ColorSchemeVariant>,
    /// `--palette-wallpaper <PATH>` — QA only. The image the Color
    /// Scheme page's variant grid derives its previews from, when no
    /// `--palette-file` fixture is given. `None` uses a fixed seed.
    pub palette_wallpaper: Option<std::path::PathBuf>,
}

/// See [`CliArgs::surface_format`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceFormat {
    Fp16,
    EightBit,
    TenBit,
}

impl SurfaceFormat {
    /// The exact `HYPRNUX_SURFACE_FORMAT` value this variant sets.
    pub fn env_value(self) -> &'static str {
        match self {
            Self::Fp16 => "fp16",
            Self::EightBit => "8bit",
            Self::TenBit => "10bit",
        }
    }
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            page: None,
            theme_dark: None,
            window_theme: None,
            glass: None,
            blur: None,
            variant: 1,
            roundness: None,
            contrast: None,
            glass_tint: None,
            opaque: None,
            size: None,
            nav: None,
            composition: None,
            chrome_style: None,
            chrome_side: None,
            show_title: None,
            app_menus: None,
            super_key: None,
            secondary_button: None,
            scroll_offset: 0.0,
            page_scroll: 0.0,
            clip_offset: None,
            qa_close_after: None,
            qa_redraw_every_frame: false,
            light_glass_floor: None,
            open_menu: false,
            hover_rail: None,
            open_modal: false,
            open_dialog: false,
            dialog_veil: None,
            open_viewer: None,
            hero_slide: None,
            skeleton_phase: None,
            open_panel: false,
            panel_on: false,
            sort_choice: None,
            open_sort: false,
            open_side_sheet: false,
            side_sheet_glass: false,
            side_sheet_scrim: false,
            side_sheet_style: hyprnux_ui::components::SheetStyle::default(),
            open_select: false,
            action_bar_scrolled: false,
            text_legibility: None,
            accent: None,
            surface_format: None,
            menu_material: None,
            number_style: None,
            keycaps_style: None,
            text_scale: None,
            font: None,
            font_mono: None,
            font_small: None,
            font_menu: None,
            font_window_title: None,
            title_scaling: None,
            text_size_control: None,
            text_size_value: None,
            picker_rows: None,
            picker_open: false,
            picker_query: None,
            picker_sample: None,
            picker_expanded: false,
            picker_narrow: false,
            shortcut_recording: false,
            glass_preset: None,
            app_id: None,
            glass_preset_all: false,
            reduce_motion: None,
            window_glass_only: false,
            focus_index: None,
            daynight_now: None,
            menu_glass: None,
            heading_etch: None,
            chrome_dot: None,
            time_field_style: None,
            time_field_select: None,
            palette_file: None,
            search_text: None,
            palette_variant: None,
            palette_wallpaper: None,
        }
    }
}

impl CliArgs {
    pub fn usage() -> &'static str {
        "usage: showcase [--page <slug>] [--theme dark|light] [--window-theme dark|light] [--glass on|off] \
[--blur on|off] [--variant N|etch=0|1|2|dot=12|14|16|floor=55|75] [--roundness F] [--contrast] \
[--glass-tint transparent|clear|regular|frosted] [--opaque] [--size WxH] \
[--nav sidebar|rail] [--composition flush|card|panels] \
[--chrome-style handle|dots|menu|none] \
[--chrome-side left|center|right] [--show-title on|off] [--app-menus window|bar] \
[--super-key text|command|hyprnux|tux|window-glyph] [--secondary-button flat|raised|glass] \
[--text-legibility standard|enhanced|maximum] [--accent '#rrggbb'] \
[--surface-format fp16|8bit|10bit] [--menu-material 1|2] [--open-select] [--action-bar-scrolled] \
[--number-style 1|2|3] [--keycaps-style 1|2|3] \
[--text-scale F] [--font <family>] [--font-mono <family>] \
[--font-small <family>] [--font-menu <family>] [--font-window-title <family>] \
[--title-scaling additive|proportional] \
[--text-size-control slider|segmented] [--text-size-value F] \
[--picker-rows name|sample] [--picker-open] [--picker-query <text>] [--picker-sample <text>] \
[--picker-expanded] [--picker-narrow] [--shortcut-recording] \
[--glass-preset <name>] [--app-id <id>] [--glass-preset-all] [--reduce-motion] [--window-glass-only] \
[--scroll-offset N] [--page-scroll N] [--search-text <TEXT>] [--clip-offset N] [--qa-close-after N] [--open-menu] [--hover-rail N] [--open-modal] [--open-dialog] [--dialog-veil none|blur] [--open-panel] [--panel-on] [--sort-choice N] [--open-sort] [--open-side-sheet] [--side-sheet-material opaque|glass] [--side-sheet-scrim] [--side-sheet-style flush|inspector|drawer] [--focus-index N] \
[--menu-glass inapp|compositor] [--daynight-now <ISO-8601 UTC>] \
[--time-field-style 1|2|3] [--time-field-select hour|minute|ampm] \
[--palette-file <PATH>] [--palette-variant <name>] [--palette-wallpaper <PATH>]"
    }

    /// Parses CLI flags. Returns `Err(message)` — never panics — on an
    /// unknown flag, a missing value, or a value that fails to parse; the
    /// caller prints the message plus `usage()` and exits(2).
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.peekable();

        while let Some(flag) = args.next() {
            match flag.as_str() {
                "--page" => {
                    let value = Self::next_value(&mut args, "--page")?;
                    out.page = Some(
                        Page::from_slug(&value)
                            .ok_or_else(|| format!("error: unknown --page slug '{value}'"))?,
                    );
                }
                "--window-theme" => {
                    let value = Self::next_value(&mut args, "--window-theme")?;
                    out.window_theme = Some(match value.as_str() {
                        "dark" => true,
                        "light" => false,
                        other => {
                            return Err(format!(
                                "error: --window-theme expects dark|light, got '{other}'"
                            ))
                        }
                    });
                }
                "--theme" => {
                    let value = Self::next_value(&mut args, "--theme")?;
                    out.theme_dark = Some(match value.as_str() {
                        "dark" => true,
                        "light" => false,
                        other => {
                            return Err(format!("error: --theme expects dark|light, got '{other}'"))
                        }
                    });
                }
                "--glass" => {
                    out.glass = Some(Self::parse_on_off("--glass", &mut args)?);
                }
                "--blur" => {
                    out.blur = Some(Self::parse_on_off("--blur", &mut args)?);
                }
                "--variant" => {
                    let value = Self::next_value(&mut args, "--variant")?;
                    if let Some(dot) = value.strip_prefix("dot=") {
                        out.chrome_dot = Some(match dot {
                            "12" => 12.0,
                            "14" => 14.0,
                            "16" => 16.0,
                            _ => {
                                return Err(format!(
                                    "error: --variant dot= expects 12, 14 or 16, got '{dot}'"
                                ))
                            }
                        });
                    } else if let Some(floor) = value.strip_prefix("floor=") {
                        out.light_glass_floor = Some(match floor {
                            "55" => 0.55,
                            "75" => 0.75,
                            _ => {
                                return Err(format!(
                                    "error: --variant floor= expects 55 or 75, got '{floor}'"
                                ))
                            }
                        });
                    } else if let Some(etch) = value.strip_prefix("etch=") {
                        out.heading_etch = Some(match etch {
                            "0" => HeadingEtch::None,
                            "1" => HeadingEtch::Etched,
                            "2" => HeadingEtch::Subtle,
                            _ => {
                                return Err(format!(
                                    "error: --variant etch= expects 0, 1 or 2, got '{etch}'"
                                ))
                            }
                        });
                    } else {
                        out.variant = value.parse::<u8>().map_err(|_| {
                            format!(
                                "error: --variant expects an integer, etch=0|1|2, dot=12|14|16 or floor=55|75, got '{value}'"
                            )
                        })?;
                    }
                }
                "--roundness" => {
                    let value = Self::next_value(&mut args, "--roundness")?;
                    out.roundness = Some(value.parse::<f32>().map_err(|_| {
                        format!("error: --roundness expects a float, got '{value}'")
                    })?);
                }
                "--contrast" => {
                    out.contrast = Some(true);
                }
                "--glass-tint" => {
                    let value = Self::next_value(&mut args, "--glass-tint")?;
                    out.glass_tint = Some(match value.as_str() {
                        "transparent" => GlassIntensity::Transparent,
                        "clear" => GlassIntensity::Clear,
                        "regular" => GlassIntensity::Regular,
                        "frosted" => GlassIntensity::Frosted,
                        other => {
                            return Err(format!(
                                "error: --glass-tint expects transparent|clear|regular|frosted, got '{other}'"
                            ))
                        }
                    });
                }
                "--opaque" => {
                    out.opaque = Some(true);
                }
                "--chrome-style" => {
                    let value = Self::next_value(&mut args, "--chrome-style")?;
                    out.chrome_style = Some(match value.as_str() {
                        "handle" => ChromeStyle::Handle,
                        "dots" => ChromeStyle::Dots,
                        "menu" => ChromeStyle::Menu,
                        "none" => ChromeStyle::None,
                        other => {
                            return Err(format!(
                                "error: --chrome-style expects handle|dots|menu|none, got '{other}'"
                            ))
                        }
                    });
                }
                "--chrome-side" => {
                    let value = Self::next_value(&mut args, "--chrome-side")?;
                    out.chrome_side = Some(match value.as_str() {
                        "left" => WindowControlsSide::Left,
                        "center" => WindowControlsSide::Center,
                        "right" => WindowControlsSide::Right,
                        other => {
                            return Err(format!(
                                "error: --chrome-side expects left|center|right, got '{other}'"
                            ))
                        }
                    });
                }
                "--super-key" => {
                    use hyprnux_ui::appearance::SuperKeyStyle;
                    let value = Self::next_value(&mut args, "--super-key")?;
                    out.super_key = Some(match value.as_str() {
                        "text" => SuperKeyStyle::Text,
                        "command" => SuperKeyStyle::Command,
                        "hyprnux" => SuperKeyStyle::Hyprnux,
                        "tux" => SuperKeyStyle::Tux,
                        "window-glyph" => SuperKeyStyle::WindowGlyph,
                        other => {
                            return Err(format!(
                                "error: --super-key expects text|command|hyprnux|tux|window-glyph, got '{other}'"
                            ))
                        }
                    });
                }
                "--secondary-button" => {
                    use hyprnux_ui::appearance::SecondaryButtonStyle;
                    let value = Self::next_value(&mut args, "--secondary-button")?;
                    out.secondary_button = Some(match value.as_str() {
                        "flat" => SecondaryButtonStyle::Flat,
                        "raised" => SecondaryButtonStyle::Raised,
                        "glass" => SecondaryButtonStyle::Glass,
                        other => {
                            return Err(format!(
                                "error: --secondary-button expects flat|raised|glass, got '{other}'"
                            ))
                        }
                    });
                }
                "--show-title" => {
                    let value = Self::next_value(&mut args, "--show-title")?;
                    out.show_title = Some(match value.as_str() {
                        "on" => true,
                        "off" => false,
                        other => {
                            return Err(format!(
                                "error: --show-title expects on|off, got '{other}'"
                            ))
                        }
                    });
                }
                "--app-menus" => {
                    let value = Self::next_value(&mut args, "--app-menus")?;
                    out.app_menus = Some(match value.as_str() {
                        "window" => true,
                        "bar" => false,
                        other => {
                            return Err(format!(
                                "error: --app-menus expects window|bar, got '{other}'"
                            ))
                        }
                    });
                }
                "--size" => {
                    let value = Self::next_value(&mut args, "--size")?;
                    let (w, h) = value
                        .split_once('x')
                        .ok_or_else(|| format!("error: --size expects WxH, got '{value}'"))?;
                    let w: f32 = w
                        .parse()
                        .map_err(|_| format!("error: --size expects WxH, got '{value}'"))?;
                    let h: f32 = h
                        .parse()
                        .map_err(|_| format!("error: --size expects WxH, got '{value}'"))?;
                    out.size = Some((w, h));
                }
                "--nav" => {
                    let value = Self::next_value(&mut args, "--nav")?;
                    out.nav = Some(match value.as_str() {
                        "sidebar" => NavStyle::Sidebar,
                        "rail" => NavStyle::Rail,
                        other => {
                            return Err(format!("error: --nav expects sidebar|rail, got '{other}'"))
                        }
                    });
                }
                "--composition" => {
                    let value = Self::next_value(&mut args, "--composition")?;
                    out.composition = Some(match value.as_str() {
                        "flush" => ShellComposition::Flush,
                        "card" => ShellComposition::Card,
                        "panels" => ShellComposition::Panels,
                        other => {
                            return Err(format!(
                                "error: --composition expects flush|card|panels, got '{other}'"
                            ))
                        }
                    });
                }
                "--search-text" => {
                    out.search_text = Some(Self::next_value(&mut args, "--search-text")?);
                }
                "--page-scroll" => {
                    let value = Self::next_value(&mut args, "--page-scroll")?;
                    out.page_scroll = value.parse::<f32>().map_err(|_| {
                        format!("error: --page-scroll expects a float, got '{value}'")
                    })?;
                }
                "--scroll-offset" => {
                    let value = Self::next_value(&mut args, "--scroll-offset")?;
                    out.scroll_offset = value.parse::<f32>().map_err(|_| {
                        format!("error: --scroll-offset expects a float, got '{value}'")
                    })?;
                }
                "--clip-offset" => {
                    let value = Self::next_value(&mut args, "--clip-offset")?;
                    out.clip_offset = Some(value.parse::<f32>().map_err(|_| {
                        format!("error: --clip-offset expects a float, got '{value}'")
                    })?);
                }
                "--qa-close-after" => {
                    let value = Self::next_value(&mut args, "--qa-close-after")?;
                    out.qa_close_after = Some(value.parse::<u64>().map_err(|_| {
                        format!("error: --qa-close-after expects whole seconds, got '{value}'")
                    })?);
                }
                "--open-menu" => {
                    out.open_menu = true;
                }
                "--open-modal" => {
                    out.open_modal = true;
                }
                "--open-dialog" => {
                    out.open_dialog = true;
                }
                "--dialog-veil" => {
                    use hyprnux_ui::components::Veil;
                    let value = Self::next_value(&mut args, "--dialog-veil")?;
                    out.dialog_veil = Some(match value.as_str() {
                        "none" => Veil::None,
                        "blur" => Veil::Blur,
                        other => {
                            return Err(format!(
                                "error: --dialog-veil expects none|blur, got '{other}'"
                            ))
                        }
                    });
                }
                "--open-viewer" => {
                    let value = Self::next_value(&mut args, "--open-viewer")?;
                    out.open_viewer = Some(value.parse::<usize>().map_err(|_| {
                        format!("error: --open-viewer expects a picture index, got '{value}'")
                    })?);
                }
                "--skeleton-phase" => {
                    let value = Self::next_value(&mut args, "--skeleton-phase")?;
                    out.skeleton_phase = Some(
                        value
                            .parse::<f32>()
                            .ok()
                            .filter(|phase| (0.0..=1.0).contains(phase))
                            .ok_or_else(|| {
                                format!("error: --skeleton-phase expects 0 to 1, got '{value}'")
                            })?,
                    );
                }
                "--hero-slide" => {
                    let value = Self::next_value(&mut args, "--hero-slide")?;
                    out.hero_slide = Some(value.parse::<usize>().map_err(|_| {
                        format!("error: --hero-slide expects a slide index, got '{value}'")
                    })?);
                }
                "--open-panel" => {
                    out.open_panel = true;
                }
                "--panel-on" => {
                    out.panel_on = true;
                }
                "--sort-choice" => {
                    let value = Self::next_value(&mut args, "--sort-choice")?;
                    out.sort_choice = Some(value.parse::<usize>().map_err(|_| {
                        format!("error: --sort-choice expects an order index, got '{value}'")
                    })?);
                }
                "--open-sort" => {
                    out.open_sort = true;
                }
                "--open-side-sheet" => {
                    out.open_side_sheet = true;
                }
                "--side-sheet-material" => {
                    let value = Self::next_value(&mut args, "--side-sheet-material")?;
                    out.side_sheet_glass = match value.as_str() {
                        "opaque" => false,
                        "glass" => true,
                        other => {
                            return Err(format!(
                                "error: --side-sheet-material expects opaque|glass, got '{other}'"
                            ))
                        }
                    };
                }
                "--side-sheet-scrim" => {
                    out.side_sheet_scrim = true;
                }
                "--side-sheet-style" => {
                    use hyprnux_ui::components::SheetStyle;
                    let value = Self::next_value(&mut args, "--side-sheet-style")?;
                    out.side_sheet_style = match value.as_str() {
                        "flush" => SheetStyle::Flush,
                        "inspector" => SheetStyle::Inspector,
                        "drawer" => SheetStyle::Drawer,
                        other => {
                            return Err(format!(
                                "error: --side-sheet-style expects flush|inspector|drawer, got '{other}'"
                            ))
                        }
                    };
                }
                "--open-select" => {
                    out.open_select = true;
                }
                "--action-bar-scrolled" => {
                    out.action_bar_scrolled = true;
                }
                "--menu-material" => {
                    let value = Self::next_value(&mut args, "--menu-material")?;
                    out.menu_material = Some(match value.as_str() {
                        "1" => MenuMaterial::Regular,
                        "2" => MenuMaterial::Thick,
                        other => {
                            return Err(format!(
                                "error: --menu-material expects 1|2, got '{other}'"
                            ))
                        }
                    });
                }
                "--text-legibility" => {
                    let value = Self::next_value(&mut args, "--text-legibility")?;
                    out.text_legibility = Some(match value.as_str() {
                        "standard" => TextLegibility::Standard,
                        "enhanced" => TextLegibility::Enhanced,
                        "maximum" => TextLegibility::Maximum,
                        other => {
                            return Err(format!(
                                "error: --text-legibility expects standard|enhanced|maximum, got '{other}'"
                            ))
                        }
                    });
                }
                "--accent" => {
                    let value = Self::next_value(&mut args, "--accent")?;
                    if parse_hex_color(&value).is_none() {
                        return Err(format!("error: --accent expects '#rrggbb', got '{value}'"));
                    }
                    out.accent = Some(value);
                }
                "--surface-format" => {
                    let value = Self::next_value(&mut args, "--surface-format")?;
                    out.surface_format = Some(match value.as_str() {
                        "fp16" => SurfaceFormat::Fp16,
                        "8bit" => SurfaceFormat::EightBit,
                        "10bit" => SurfaceFormat::TenBit,
                        other => {
                            return Err(format!(
                                "error: --surface-format expects fp16|8bit|10bit, got '{other}'"
                            ))
                        }
                    });
                }
                "--number-style" => {
                    let value = Self::next_value(&mut args, "--number-style")?;
                    out.number_style = Some(match value.as_str() {
                        "1" => NumberInputStyle::Inline,
                        "2" => NumberInputStyle::MacOs,
                        "3" => NumberInputStyle::Ios,
                        other => {
                            return Err(format!(
                                "error: --number-style expects 1|2|3, got '{other}'"
                            ))
                        }
                    });
                }
                "--keycaps-style" => {
                    let value = Self::next_value(&mut args, "--keycaps-style")?;
                    out.keycaps_style = Some(match value.as_str() {
                        "1" => KeycapsStyle::Outlined,
                        "2" => KeycapsStyle::Raised,
                        "3" => KeycapsStyle::Inline,
                        other => {
                            return Err(format!(
                                "error: --keycaps-style expects 1|2|3, got '{other}'"
                            ))
                        }
                    });
                }
                "--text-scale" => {
                    let value = Self::next_value(&mut args, "--text-scale")?;
                    out.text_scale = Some(value.parse::<f32>().map_err(|_| {
                        format!("error: --text-scale expects a float, got '{value}'")
                    })?);
                }
                "--font" => {
                    out.font = Some(Self::next_value(&mut args, "--font")?);
                }
                "--font-mono" => {
                    out.font_mono = Some(Self::next_value(&mut args, "--font-mono")?);
                }
                "--font-small" => {
                    out.font_small = Some(Self::next_value(&mut args, "--font-small")?);
                }
                "--font-menu" => {
                    out.font_menu = Some(Self::next_value(&mut args, "--font-menu")?);
                }
                "--font-window-title" => {
                    out.font_window_title =
                        Some(Self::next_value(&mut args, "--font-window-title")?);
                }
                "--title-scaling" => {
                    let value = Self::next_value(&mut args, "--title-scaling")?;
                    out.title_scaling = Some(match value.as_str() {
                        "additive" => TitleScaling::Additive,
                        "proportional" => TitleScaling::Proportional,
                        other => {
                            return Err(format!(
                            "error: --title-scaling expects additive|proportional, got '{other}'"
                        ))
                        }
                    });
                }
                "--text-size-control" => {
                    let value = Self::next_value(&mut args, "--text-size-control")?;
                    out.text_size_control = Some(match value.as_str() {
                        "slider" => TextSizeControl::Slider,
                        "segmented" => TextSizeControl::Segmented,
                        other => {
                            return Err(format!(
                                "error: --text-size-control expects slider|segmented, got '{other}'"
                            ))
                        }
                    });
                }
                "--text-size-value" => {
                    let value = Self::next_value(&mut args, "--text-size-value")?;
                    out.text_size_value = Some(value.parse::<f64>().map_err(|_| {
                        format!("error: --text-size-value expects a float, got '{value}'")
                    })?);
                }
                "--picker-rows" => {
                    let value = Self::next_value(&mut args, "--picker-rows")?;
                    out.picker_rows = Some(match value.as_str() {
                        "name" => PickerRowsArg::Name,
                        "sample" => PickerRowsArg::Sample,
                        other => {
                            return Err(format!(
                                "error: --picker-rows expects name|sample, got '{other}'"
                            ))
                        }
                    });
                }
                "--picker-open" => {
                    out.picker_open = true;
                }
                "--picker-query" => {
                    out.picker_query = Some(Self::next_value(&mut args, "--picker-query")?);
                }
                "--picker-sample" => {
                    out.picker_sample = Some(Self::next_value(&mut args, "--picker-sample")?);
                }
                "--picker-expanded" => {
                    out.picker_expanded = true;
                }
                "--picker-narrow" => {
                    out.picker_narrow = true;
                }
                "--shortcut-recording" => {
                    out.shortcut_recording = true;
                }
                "--glass-preset" => {
                    out.glass_preset = Some(Self::next_value(&mut args, "--glass-preset")?);
                }
                "--app-id" => {
                    out.app_id = Some(Self::next_value(&mut args, "--app-id")?);
                }
                "--glass-preset-all" => {
                    out.glass_preset_all = true;
                }
                "--qa-redraw-every-frame" => {
                    out.qa_redraw_every_frame = true;
                }
                "--reduce-motion" => {
                    out.reduce_motion = Some(true);
                }
                "--window-glass-only" => {
                    out.window_glass_only = true;
                }
                "--menu-glass" => {
                    let value = Self::next_value(&mut args, "--menu-glass")?;
                    out.menu_glass = Some(match value.as_str() {
                        "inapp" => OverlayGlass::InApp,
                        "compositor" => OverlayGlass::Compositor,
                        other => {
                            return Err(format!(
                                "error: --menu-glass expects inapp|compositor, got '{other}'"
                            ))
                        }
                    });
                }
                "--hover-rail" => {
                    let value = Self::next_value(&mut args, "--hover-rail")?;
                    out.hover_rail = Some(value.parse::<usize>().map_err(|_| {
                        format!("error: --hover-rail expects a non-negative integer, got '{value}'")
                    })?);
                }
                "--focus-index" => {
                    let value = Self::next_value(&mut args, "--focus-index")?;
                    out.focus_index = Some(value.parse::<usize>().map_err(|_| {
                        format!(
                            "error: --focus-index expects a non-negative integer, got '{value}'"
                        )
                    })?);
                }
                "--daynight-now" => {
                    let value = Self::next_value(&mut args, "--daynight-now")?;
                    if hyprnux_ui::appearance::daynight::parse_iso8601_utc_to_unix(&value).is_none()
                    {
                        return Err(format!(
                            "error: --daynight-now expects an ISO-8601 UTC instant (e.g. '2026-06-21T21:00:00Z'), got '{value}'"
                        ));
                    }
                    out.daynight_now = Some(value);
                }
                "--time-field-style" => {
                    let value = Self::next_value(&mut args, "--time-field-style")?;
                    out.time_field_style = Some(match value.as_str() {
                        "1" => TimeFieldStyle::Inline,
                        "2" => TimeFieldStyle::Stepper,
                        "3" => TimeFieldStyle::Segmented,
                        other => {
                            return Err(format!(
                                "error: --time-field-style expects 1|2|3, got '{other}'"
                            ))
                        }
                    });
                }
                "--time-field-select" => {
                    let value = Self::next_value(&mut args, "--time-field-select")?;
                    out.time_field_select = Some(match value.as_str() {
                        "hour" => TimeFieldSegmentArg::Hour,
                        "minute" => TimeFieldSegmentArg::Minute,
                        "ampm" => TimeFieldSegmentArg::AmPm,
                        other => {
                            return Err(format!(
                                "error: --time-field-select expects hour|minute|ampm, got '{other}'"
                            ))
                        }
                    });
                }
                "--palette-file" => {
                    let value = Self::next_value(&mut args, "--palette-file")?;
                    out.palette_file = Some(value);
                }
                "--palette-wallpaper" => {
                    let value = Self::next_value(&mut args, "--palette-wallpaper")?;
                    out.palette_wallpaper = Some(std::path::PathBuf::from(value));
                }
                "--palette-variant" => {
                    use hyprnux_ui::appearance::ColorSchemeVariant;
                    let value = Self::next_value(&mut args, "--palette-variant")?;
                    out.palette_variant = Some(match value.as_str() {
                        "tonalSpot" => ColorSchemeVariant::TonalSpot,
                        "vibrant" => ColorSchemeVariant::Vibrant,
                        "expressive" => ColorSchemeVariant::Expressive,
                        "fidelity" => ColorSchemeVariant::Fidelity,
                        "content" => ColorSchemeVariant::Content,
                        "fruitSalad" => ColorSchemeVariant::FruitSalad,
                        "rainbow" => ColorSchemeVariant::Rainbow,
                        "neutral" => ColorSchemeVariant::Neutral,
                        "monochrome" => ColorSchemeVariant::Monochrome,
                        other => {
                            return Err(format!(
                                "error: --palette-variant expects one of tonalSpot|vibrant|\
                                 expressive|fidelity|content|fruitSalad|rainbow|neutral|\
                                 monochrome, got '{other}'"
                            ))
                        }
                    });
                }
                other => {
                    return Err(format!("error: unknown flag '{other}'"));
                }
            }
        }

        Ok(out)
    }

    fn next_value(
        args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
        flag: &str,
    ) -> Result<String, String> {
        args.next()
            .ok_or_else(|| format!("error: {flag} requires a value"))
    }

    fn parse_on_off(
        flag: &str,
        args: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    ) -> Result<bool, String> {
        let value = Self::next_value(args, flag)?;
        match value.as_str() {
            "on" => Ok(true),
            "off" => Ok(false),
            other => Err(format!("error: {flag} expects on|off, got '{other}'")),
        }
    }
}
