//! Runtime-configurable appearance settings, shared by every `hyprnux-ui`
//! consumer and by the shell, kept in this
//! standalone crate so a future portal daemon or other non-`iced` tool can
//! read/write the same `appearance.json` without pulling in a UI toolkit.
//!
//! [`Appearance`] is the struct every app loads, watches, and hands to
//! `hyprnux-ui`'s `theme::HyprnuxTheme::apply_appearance`. It is read from
//! the desktop-wide `appearance.json` cascade — see [`cascade`]'s module doc
//! for the five tiers (new/legacy × user/system, plus the embedded
//! default), the leaf-level deep merge, and the new-user tombstone rule.
//! `hyprnux-shell`'s own config cascade is read as a **legacy** source
//! there, so a value set in it keeps applying (see
//! `docs/appearance-schema.md`). `hyprnux-ui` picks changes to any tier up
//! live via its own `appearance::watch::subscription`, purely event-driven
//! (inotify), never polled — that plumbing needs `iced::Subscription`, so
//! it lives in `hyprnux-ui` itself, built on this crate's pure
//! [`cascade::load`].
//!
//! `theme: ThemeMode::System` needs an actual dark/light answer at apply
//! time; `hyprnux-ui`'s `appearance::system_theme` resolves that from a real
//! day/night rhythm (sun position at the system's own location, or a fixed
//! custom time window — see [`daynight`] and
//! `docs/auto-theme-daynight-plan.md`), not the desktop portal. All the
//! actual computation lives in this crate's pure, unit-tested [`daynight`]
//! module; only the runtime subscription plumbing (a background thread, a
//! `timerfd`, an `iced::Subscription`) lives in `hyprnux-ui`.
//!
//! ## The `Palette` slot
//!
//! [`Appearance`] (a type alias for [`AppearanceModel<()>`]) is backed by
//! [`AppearanceModel`], generic over its `palette` field
//! (`AppearanceModel<Palette = ()>`) rather than hard-coding a concrete
//! palette type: the real Material You palette is
//! `iced::Color`-typed and lives entirely in `hyprnux-ui`'s own
//! `appearance::palette` module, which this crate must never depend on.
//! `hyprnux-ui` names its own `Appearance` as the concrete alias
//! `hyprnux_appearance::appearance::AppearanceModel<palette::Palette>` and
//! uses [`AppearanceModel::with_palette`] to fill that slot in after calling
//! this crate's [`cascade::load`] (which always returns `palette: None` —
//! it has no palette type of its own to fill the slot with). See
//! [`AppearanceModel::palette`]'s own doc. This crate's own code (the
//! `Appearance` alias, [`cascade::load`], every test) never needs a concrete
//! palette type at all, so it always uses the bare, non-generic `Appearance`
//! (== `AppearanceModel<()>`) — writing the generic name explicitly (rather
//! than relying on its default type parameter) is only needed where a
//! concrete type genuinely isn't known yet, e.g. inside a generic fn.

use serde::{Deserialize, Serialize};

use crate::color::Rgba;

pub mod cascade;
pub mod daynight;
pub mod palette;
pub mod scheme;

/// The full set of user-facing visual preferences this design system
/// exposes, serialized flat (camelCase, no nesting beyond `background`/
/// `fontSizes`) as `appearance.json` — see [`cascade`]. Every field has a
/// default (see [`Default`]), so a completely-missing file, or one missing
/// individual keys, always deserializes to something valid — never an
/// error, never a panic.
///
/// Generic over its [`Self::palette`] slot's type (defaulting to `()`, i.e.
/// "no palette at all") — see this module's own doc for why. A consumer
/// that has no notion of a Material You palette (a portal daemon, a CLI)
/// just uses [`Appearance`] (== `AppearanceModel<()>`), the alias this
/// crate's own functions all return; `hyprnux-ui` instantiates
/// `AppearanceModel` with its own `iced::Color`-typed `Palette` instead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    default,
    bound(serialize = "", deserialize = "")
)]
pub struct AppearanceModel<Palette = ()> {
    /// Dark, light, or resolved from a real day/night rhythm at apply time
    /// — see [`ThemeMode::System`].
    pub theme: ThemeMode,
    /// How [`ThemeMode::System`] resolves — only read when `theme` is
    /// `System` (see `docs/auto-theme-daynight-plan.md`). See
    /// [`ThemeSchedule`]'s own doc.
    pub theme_schedule: ThemeSchedule,
    /// Which liquid-glass preset (or custom tint) backs every material
    /// tier's `hyprnux-ui::LiquidGlassConfig`.
    pub background: BackgroundMode,
    /// Raises every material tier's opacity floor and pins vibrancy to
    /// its floor for the session — see
    /// `HyprnuxTheme::increase_contrast`/`effective_vibrancy`.
    pub increase_contrast: bool,
    /// Forces glass to its most opaque state regardless of `background`
    /// (Apple's "Reduce Transparency" precedent) — see
    /// `HyprnuxTheme::apply_appearance`.
    pub reduce_transparency: bool,
    /// Skips motion (an accessibility preference, the same axis
    /// `hyprnux-shell/services/Appearance.qml` zeroes its own QML
    /// durations/springs/shakes for). Applied by
    /// `HyprnuxTheme::apply_appearance` through `set_reduce_motion`. The
    /// legacy `designSystem` object carries the same key.
    pub reduce_motion: bool,
    /// Corner-roundness scalar fed to `HyprnuxTheme::set_roundness`,
    /// `0.0..=1.5`. `0.0` is true square, `1.0` the shipped default.
    pub roundness: f32,
    /// When the custom title-bar chrome strip renders at all.
    pub window_controls: ChromeVisibility,
    /// Whether a Hyprnux app shows its window title (the name at the top
    /// of its sidebar). Hyprland draws no title bar on other windows, so
    /// this reaches Hyprnux apps only.
    pub show_window_title: bool,
    /// Whether a Hyprnux app shows its menus (File, Edit…) in its own
    /// window. `false` hands them to the desktop's menu bar through
    /// `org_kde_kwin_appmenu`, the protocol KDE/Qt apps use; an app keeps
    /// them in its window while nothing on the desktop shows them.
    pub show_app_menus: bool,
    /// Which visual family the window-controls cluster renders as — see
    /// [`ChromeStyle`].
    pub window_controls_style: ChromeStyle,
    /// Where the window controls sit — see [`WindowControlsSide`].
    pub window_controls_side: WindowControlsSide,
    /// How the SUPER key shows on a keycap — see [`SuperKeyStyle`].
    pub super_key_style: SuperKeyStyle,
    /// How a secondary button is drawn — see [`SecondaryButtonStyle`].
    pub secondary_button_style: SecondaryButtonStyle,
    /// Which element occupies the sidebar/rail slot — see [`NavStyle`].
    /// User-selectable; `Sidebar` is the default (see `hyprnux-ui`'s
    /// CONTRIBUTING.md `--nav`/`--composition` legend).
    pub navigation_style: NavStyle,
    /// How the sidebar/rail and content column meet the window glass and
    /// each other — see [`ShellComposition`]. User-selectable across all
    /// three compositions; `Flush` is the default (see `hyprnux-ui`'s
    /// CONTRIBUTING.md `--nav`/`--composition` legend).
    pub shell_composition: ShellComposition,
    /// Which light-mode muted-ink tuning `SemanticColors::light_tuned`
    /// resolves to — see [`TextLegibility`]. **The default is `Standard`**;
    /// `Enhanced`/`Maximum` apply only when the user picks them.
    pub text_legibility: TextLegibility,
    /// `"#rrggbb"`, or `None` if never set — the desktop-wide accent color
    /// (a Hyprnux setting, not a shell one). Applied by `HyprnuxTheme::apply_appearance` through
    /// `set_accent`, which derives `accent`/`accent_strong` with the shell's
    /// own math. `None` or an unparsable string keeps the token accent, same
    /// convention as `background`'s `Custom { color, .. }` — see
    /// `hyprnux-ui`'s `appearance::parse_hex_color`.
    pub accent_color: Option<String>,
    /// Which accent source the theme follows, and which Material You
    /// variant a wallpaper-derived palette resolves to — see
    /// [`ColorSchemeConfig`]. `source: Accent` (the default) reproduces
    /// the `accent_color`-based look byte-for-byte, `resolved`/`palette`
    /// entirely ignored; `hyprnux-ui` never computes a palette itself, only
    /// reads one the `hyprnux-palette` binary already wrote — see
    /// [`Self::palette`].
    pub color_scheme: ColorSchemeConfig,
    /// The Material You palette last read from
    /// `$XDG_STATE_HOME/hyprnux/palette.json`. **Not part of
    /// `appearance.json`** (never serialized: derived state written by a
    /// separate binary, not a preference), so this doesn't round-trip
    /// through JSON at all. **Not this crate's concern**: this crate has no
    /// palette type of its own (see this module's own doc on the
    /// `Palette` slot) — [`cascade::load`] always leaves this `None`;
    /// `hyprnux-ui`'s own `appearance::cascade::load` wrapper fills it in
    /// via [`Self::with_palette`] straight from disk, after the rest of
    /// this struct has already resolved from the ordinary five-tier
    /// cascade.
    #[serde(skip)]
    pub palette: Option<Palette>,
    /// Font family/scale/per-role-size preferences — see [`FontPrefs`].
    /// Applied to `hyprnux-ui`'s `tokens::typography`/`HyprnuxTheme::fonts()`
    /// via `HyprnuxTheme::set_fonts` (called from `apply_appearance`).
    /// Serialized flat (`#[serde(flatten)]`): `fontFamily`/`fontFamilyMono`/
    /// `fontFamilySmall`/`fontFamilyMenu`/`fontFamilyWindowTitle`/
    /// `textScale`/`fontSizes` all sit alongside this struct's other fields
    /// in `appearance.json`, not nested under a `"fonts"` key.
    #[serde(flatten)]
    pub fonts: FontPrefs,
    /// The `glass` section of `appearance.json` read as looks
    /// ([`crate::glass::LooksConfig::from_json`], which migrates a preset-model section in
    /// memory): what apps draw and tag their glass from. Distinct from `background`'s
    /// [`LiquidPresetName`] intensity, which drives the flat tint of ordinary, non-glass surfaces.
    /// Filled by [`cascade::deserialize_tolerant`], so by [`cascade::load`]; never serialized,
    /// and a plain serde deserialize of this struct leaves it at its default (every slot on its
    /// default look).
    #[serde(skip)]
    pub glass_looks: crate::glass::LooksConfig,
    /// The `glass.dialog` entry ([`crate::glass::dialog_override`]): the fields laid over the
    /// fixed dialog material ([`crate::glass::dialog_material`]). Filled, never serialized and
    /// left at `None` by a plain serde deserialize, exactly like [`Self::glass_looks`].
    #[serde(skip)]
    pub glass_dialog: Option<crate::glass::Material>,
}

/// The concrete, non-generic form of [`AppearanceModel`] this crate's own
/// code uses throughout (`cascade::load`, every test): "no palette at all".
/// See [`AppearanceModel`]'s own doc and this module's "The `Palette` slot"
/// section for why the struct itself is generic while this alias isn't.
pub type Appearance = AppearanceModel<()>;

impl<Palette> Default for AppearanceModel<Palette> {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            theme_schedule: ThemeSchedule::default(),
            background: BackgroundMode::default(),
            increase_contrast: false,
            reduce_transparency: false,
            reduce_motion: false,
            roundness: 1.0,
            window_controls: ChromeVisibility::Auto,
            show_window_title: false,
            show_app_menus: false,
            window_controls_style: ChromeStyle::default(),
            window_controls_side: WindowControlsSide::default(),
            super_key_style: SuperKeyStyle::default(),
            secondary_button_style: SecondaryButtonStyle::default(),
            navigation_style: NavStyle::default(),
            shell_composition: ShellComposition::default(),
            text_legibility: TextLegibility::default(),
            accent_color: Some(DEFAULT_ACCENT_COLOR.to_string()),
            color_scheme: ColorSchemeConfig::default(),
            palette: None,
            fonts: FontPrefs::default(),
            glass_looks: crate::glass::LooksConfig::default(),
            glass_dialog: None,
        }
    }
}

/// The shipped accent color — legacy key `appearance.accentColor` in
/// `hyprnux-shell/config/default.json` (same value, same format).
const DEFAULT_ACCENT_COLOR: &str = "#4D8FEB";

impl<Palette> AppearanceModel<Palette> {
    /// Clamps every bounded field to its documented range. Called after
    /// every deserialize in [`cascade::load`] so a hand-edited or
    /// corrupted config file can never produce an out-of-range theme
    /// (a negative roundness, an alpha above `1.0`, an out-of-range font
    /// size, etc.).
    pub fn clamped(mut self) -> Self {
        self.roundness = self.roundness.clamp(0.0, 1.5);
        if let BackgroundMode::Custom { alpha, .. } = &mut self.background {
            *alpha = alpha.clamp(0.0, 1.0);
        }
        self.fonts = self.fonts.clamped();
        self
    }

    /// Rebuilds this `AppearanceModel` with a different [`Self::palette`]
    /// slot type, carrying every other field over unchanged — the bridge
    /// between this crate's palette-agnostic [`Appearance`] and a consumer's
    /// own concrete palette type (e.g. `hyprnux-ui`'s `iced::Color`-typed
    /// `Palette`). See this module's own doc for why `AppearanceModel` is
    /// generic over this slot at all.
    pub fn with_palette<NewPalette>(
        self,
        palette: Option<NewPalette>,
    ) -> AppearanceModel<NewPalette> {
        AppearanceModel {
            theme: self.theme,
            theme_schedule: self.theme_schedule,
            background: self.background,
            increase_contrast: self.increase_contrast,
            reduce_transparency: self.reduce_transparency,
            reduce_motion: self.reduce_motion,
            roundness: self.roundness,
            window_controls: self.window_controls,
            show_window_title: self.show_window_title,
            show_app_menus: self.show_app_menus,
            window_controls_style: self.window_controls_style,
            window_controls_side: self.window_controls_side,
            super_key_style: self.super_key_style,
            secondary_button_style: self.secondary_button_style,
            navigation_style: self.navigation_style,
            shell_composition: self.shell_composition,
            text_legibility: self.text_legibility,
            accent_color: self.accent_color,
            color_scheme: self.color_scheme,
            palette,
            fonts: self.fonts,
            glass_looks: self.glass_looks,
            glass_dialog: self.glass_dialog,
        }
    }
}

/// Font family/scale preferences — grouped here as one type for API
/// ergonomics, but flattened back into `Appearance`'s own JSON object (see
/// [`Appearance::fonts`]'s doc). Every field has a default, matching
/// `Appearance`'s own tolerant-deserialize convention.
///
/// **Key list**: KDE parity per role. `family`/`mono` are Basic-page
/// settings (KDE's General/Fixed width); `small`/`menu`/`window_title` are
/// Advanced (KDE's Small/Menu/Window title) and each default to `""`,
/// meaning "same as `family`" — there is no separate `heading`/titles-font
/// key (KDE has no such role; in-app titles use the resolved text family,
/// same as everything else, unless a caller explicitly asks for
/// `window_title`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FontPrefs {
    /// Legacy key `appearance.fontFamily`. Body/UI text family — the
    /// default for everything, including in-app titles/headings.
    #[serde(rename = "fontFamily")]
    pub family: String,
    /// Legacy key `appearance.fontFamilyMono`. Monospace family.
    #[serde(rename = "fontFamilyMono")]
    pub mono: String,
    /// KDE "Small" — caption/label-sized text. `""` means "same as
    /// `family`".
    #[serde(rename = "fontFamilySmall")]
    pub small: String,
    /// KDE "Menu" — dropdown/menu rows (`components::menu_panel`,
    /// `menu_button`, context menus). `""` means "same as `family`".
    #[serde(rename = "fontFamilyMenu")]
    pub menu: String,
    /// KDE "Window title" — the in-app window-chrome title
    /// (`components::window_chrome`). `""` means "same as `family`".
    #[serde(rename = "fontFamilyWindowTitle")]
    pub window_title: String,
    /// Overall text scale multiplier, `0.9..=2.0`. Compounds with each
    /// individual size in [`FontSizes`] rather than replacing them.
    #[serde(rename = "textScale")]
    pub scale: f32,
    /// Per-role base point sizes — see [`FontSizes`].
    #[serde(rename = "fontSizes")]
    pub sizes: FontSizes,
}

impl Default for FontPrefs {
    fn default() -> Self {
        Self {
            family: "DM Sans".to_string(),
            mono: "JetBrains Mono".to_string(),
            small: String::new(),
            menu: String::new(),
            window_title: String::new(),
            scale: 1.0,
            sizes: FontSizes::default(),
        }
    }
}

impl FontPrefs {
    /// Clamps `scale` and every [`FontSizes`] field to their documented
    /// ranges.
    pub fn clamped(mut self) -> Self {
        self.scale = self.scale.clamp(0.9, 2.0);
        self.sizes = self.sizes.clamped();
        self
    }
}

/// Per-role base point sizes, `f32` (rounded on read — see [`Self::clamped`])
/// so a hand-edited `14.0` or a settings-UI slider value both normalize the
/// same way. Independent of [`FontPrefs::scale`], which multiplies these
/// rather than replacing them. Feeds `hyprnux-ui`'s
/// `tokens::typography::Typography::derive` (see that fn's doc for the full
/// size formula).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FontSizes {
    /// `10.0..=24.0`, default `14.0`.
    pub body: f32,
    /// `9.0..=18.0`, default `12.0`.
    pub caption: f32,
    /// `12.0..=32.0`, default `16.0`. Anchor of the in-app title ladder —
    /// see `Typography::derive`.
    pub heading: f32,
    /// `9.0..=24.0`, default `13.0`.
    pub mono: f32,
    /// `10.0..=24.0`, default `14.0`. KDE "Menu" size.
    pub menu: f32,
    /// `10.0..=32.0`, default `16.0`. KDE "Window title" size.
    pub window_title: f32,
}

impl Default for FontSizes {
    fn default() -> Self {
        Self {
            body: 14.0,
            caption: 12.0,
            heading: 16.0,
            mono: 13.0,
            menu: 14.0,
            window_title: 16.0,
        }
    }
}

impl FontSizes {
    /// Rounds every field to the nearest whole point, then clamps it to
    /// its documented range.
    pub fn clamped(mut self) -> Self {
        self.body = self.body.round().clamp(10.0, 24.0);
        self.caption = self.caption.round().clamp(9.0, 18.0);
        self.heading = self.heading.round().clamp(12.0, 32.0);
        self.mono = self.mono.round().clamp(9.0, 24.0);
        self.menu = self.menu.round().clamp(10.0, 24.0);
        self.window_title = self.window_title.round().clamp(10.0, 32.0);
        self
    }
}

/// Dark/light source of truth for every `hyprnux-ui` consumer: `theme` is
/// the *single* dark/light control of the desktop, and the shell reads
/// this key, not its own `appearance.darkMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
    /// Resolved from a real day/night rhythm at apply time (`hyprnux-ui`'s
    /// `appearance::system_theme::system_color_scheme_subscription`), per
    /// [`Appearance::theme_schedule`] — **not** the XDG desktop portal (on
    /// a bare Hyprland setup nothing writes to that portal, so "Automatic"
    /// would be indistinguishable from a permanent Dark — see
    /// `docs/auto-theme-daynight-plan.md`). See [`daynight`]'s module doc
    /// for the computation.
    #[default]
    System,
}

/// [`Appearance::theme_schedule`] — how [`ThemeMode::System`] resolves.
/// Read only when `theme == ThemeMode::System`. Every field degrades
/// independently on a bad value, the same tolerant-per-field convention
/// [`cascade::deserialize_tolerant`] uses for the rest of `Appearance` (see
/// `cascade`'s own `tolerant_theme_schedule`) — a malformed `location`
/// doesn't discard a validly-set `mode`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeSchedule {
    /// `"daynight"` (sunrise/sunset, the default) or `"customTimes"` (a
    /// fixed daily window, ignoring location entirely).
    pub mode: ScheduleMode,
    /// Where to compute sunrise/sunset for, in [`ScheduleMode::Daynight`].
    /// Ignored in [`ScheduleMode::CustomTimes`].
    pub location: ScheduleLocation,
    /// Manual override latitude (`-90.0..=90.0`), read only when
    /// `location == `[`ScheduleLocation::Manual`]. Absent, non-numeric (via
    /// [`cascade::tolerant_theme_schedule`]), or out of range: treated as if
    /// `location` were [`ScheduleLocation::Auto`] instead — see
    /// [`Self::manual_coordinates`]. Not shipped in the default tier
    /// (`src/appearance/default.json` has no `lat`/`lon` keys at all).
    /// Settings can only write scalars to dotted keys, which is why this is
    /// a top-level field rather than nested under `location`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    /// Manual override longitude (`-180.0..=180.0`, East positive), same
    /// pairing/degrade rules as [`Self::lat`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
    /// [`ScheduleMode::CustomTimes`]' dark-window start (24h). Default
    /// `19:00`. **Not** [`ScheduleMode::Daynight`]'s fallback window: when
    /// [`ScheduleLocation::Auto`] can't resolve a location,
    /// [`daynight::evaluate`] falls back to a FIXED `19:00`/`07:00` window
    /// of its own, regardless of what these two fields are set to — see
    /// that function's own doc.
    pub custom_start: TimeOfDay,
    /// [`ScheduleMode::CustomTimes`]' dark-window end (24h). Default
    /// `07:00`. Same fixed-fallback caveat as `custom_start` above.
    pub custom_end: TimeOfDay,
}

impl Default for ThemeSchedule {
    fn default() -> Self {
        Self {
            mode: ScheduleMode::default(),
            location: ScheduleLocation::default(),
            lat: None,
            lon: None,
            custom_start: TimeOfDay::new(19, 0),
            custom_end: TimeOfDay::new(7, 0),
        }
    }
}

impl ThemeSchedule {
    /// `(lat, lon)` only when `location ==` [`ScheduleLocation::Manual`]
    /// *and* both [`Self::lat`]/[`Self::lon`] are present and in range
    /// (`lat` `-90.0..=90.0`, `lon` `-180.0..=180.0`) — `None` for `Auto`,
    /// a missing coordinate, or an out-of-range one, which all behave as
    /// "use auto" per this struct's own doc. [`daynight::resolve_location`]
    /// is what actually falls through to [`daynight::auto_location`] when
    /// this returns `None`.
    pub fn manual_coordinates(&self) -> Option<(f64, f64)> {
        if self.location != ScheduleLocation::Manual {
            return None;
        }
        let lat = self.lat?;
        let lon = self.lon?;
        if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
            Some((lat, lon))
        } else {
            None
        }
    }
}

/// [`ThemeSchedule::mode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleMode {
    /// Dark between sunset and sunrise at [`ThemeSchedule::location`] —
    /// see [`daynight::sun_times`].
    #[default]
    Daynight,
    /// Dark within `[custom_start, custom_end)`, wrapping midnight when
    /// `custom_start > custom_end` — see [`daynight::evaluate`].
    CustomTimes,
}

/// [`ThemeSchedule::location`] — `"auto"` (default, derived from the system
/// timezone, see [`daynight::auto_location`]) or `"manual"`, which reads
/// [`ThemeSchedule::lat`]/[`ThemeSchedule::lon`] instead (see
/// [`ThemeSchedule::manual_coordinates`] for how those two combine with this
/// enum). Settings can only write scalars to dotted keys, so this doesn't
/// carry the coordinates itself. An unrecognized
/// string degrades to `Auto` rather than erroring — see
/// [`ScheduleLocation::deserialize`]'s impl — the same "degrade the field,
/// never the whole struct" convention as every other tolerant field in this
/// module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScheduleLocation {
    #[default]
    Auto,
    Manual,
}

impl Serialize for ScheduleLocation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            ScheduleLocation::Auto => "auto",
            ScheduleLocation::Manual => "manual",
        })
    }
}

impl<'de> Deserialize<'de> for ScheduleLocation {
    /// Accepts the literal string `"manual"`; anything else (`"auto"`, an
    /// unrecognized string, …) degrades to `Auto` — an unrecognized string
    /// is closer to "not a location override" than a hard error, per this
    /// type's own doc.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(if s == "manual" {
            ScheduleLocation::Manual
        } else {
            ScheduleLocation::Auto
        })
    }
}

/// A 24h wall-clock time (`ThemeSchedule::custom_start`/`custom_end`),
/// serialized as `"HH:MM"`. [`TimeOfDay::deserialize`] fails on an
/// unparsable string (bad shape, out-of-range hour/minute) rather than
/// silently clamping — [`cascade::tolerant_theme_schedule`] is what turns
/// that failure into "keep this one field's own default", since the right
/// default differs between `custom_start` (`19:00`) and `custom_end`
/// (`07:00`) and only the caller knows which field it's parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TimeOfDay {
    pub fn new(hour: u8, minute: u8) -> Self {
        Self { hour, minute }
    }

    /// Minutes since local midnight, `0..1440`.
    pub fn minutes_since_midnight(&self) -> u32 {
        self.hour as u32 * 60 + self.minute as u32
    }

    fn parse(s: &str) -> Option<Self> {
        let (h, m) = s.split_once(':')?;
        let hour: u8 = h.trim().parse().ok()?;
        let minute: u8 = m.trim().parse().ok()?;
        if hour > 23 || minute > 59 {
            return None;
        }
        Some(Self { hour, minute })
    }
}

impl Serialize for TimeOfDay {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{:02}:{:02}", self.hour, self.minute))
    }
}

impl<'de> Deserialize<'de> for TimeOfDay {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid time of day: {s:?}")))
    }
}

/// [`Appearance::color_scheme`] — which accent source the theme follows,
/// and which Material You variant a wallpaper-derived palette resolves to.
/// Tolerant per field, same convention as [`ThemeSchedule`]/[`cascade::
/// tolerant_theme_schedule`]: an unrecognized `source` or `variant`
/// degrades to that one field's own default rather than discarding the
/// whole object — see [`cascade::tolerant_color_scheme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ColorSchemeConfig {
    /// `"accent"` (default): the `accent_color`-based derivation.
    /// `"wallpaper"`: the theme instead follows
    /// `Appearance::palette`'s `primary`/`primary_container` for the
    /// current dark/light mode, when one is loaded — see `hyprnux-ui`'s
    /// `theme::HyprnuxTheme::resolve_colors`. Falls back to the `"accent"`
    /// behavior when no palette has been loaded yet (missing/malformed
    /// `palette.json`), never an error.
    pub source: ColorSchemeSource,
    /// Which Material You variant `hyprnux-palette` should derive the next
    /// time it runs (`hyprnux-ui` never computes a palette itself, it only
    /// reads one).
    pub variant: ColorSchemeVariant,
}

/// [`ColorSchemeConfig::source`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorSchemeSource {
    #[default]
    Accent,
    Wallpaper,
}

/// [`ColorSchemeConfig::variant`] — the full Material You `Variant`
/// vocabulary the `material-colors` crate (and Google's own implementation)
/// ships, matching `docs/shell-feature-gap-analysis.md`'s list and
/// Caelestia's own variant names exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorSchemeVariant {
    #[default]
    TonalSpot,
    Vibrant,
    Expressive,
    Fidelity,
    Content,
    FruitSalad,
    Rainbow,
    Neutral,
    Monochrome,
}

impl ColorSchemeVariant {
    /// Every variant, in the order the palette tool lists and a picker
    /// shows them — the one copy.
    pub const ALL: [Self; 9] = [
        Self::TonalSpot,
        Self::Vibrant,
        Self::Expressive,
        Self::Fidelity,
        Self::Content,
        Self::FruitSalad,
        Self::Rainbow,
        Self::Neutral,
        Self::Monochrome,
    ];

    /// Its name in `appearance.json` and on `hyprnux-palette`'s command
    /// line ("tonalSpot", "fruitSalad"…).
    pub fn name(self) -> &'static str {
        match self {
            Self::TonalSpot => "tonalSpot",
            Self::Vibrant => "vibrant",
            Self::Expressive => "expressive",
            Self::Fidelity => "fidelity",
            Self::Content => "content",
            Self::FruitSalad => "fruitSalad",
            Self::Rainbow => "rainbow",
            Self::Neutral => "neutral",
            Self::Monochrome => "monochrome",
        }
    }
}

/// Which built-in `hyprnux-ui::LiquidGlassConfig` family backs the glass
/// materials, when `background` is [`BackgroundMode::LiquidPreset`].
///
/// Serialized under the user-facing names (`"transparent"` / `"clear"` /
/// `"regular"` / `"frosted"`, matching `hyprnux-ui`'s `theme::GlassIntensity`'s own
/// `from_preset_name`/`as_preset_name`); each variant also accepts its
/// legacy internal-shader-preset name (`"subtle"` / `"standard"` /
/// `"punchy"`) on deserialize, so configs/manifests that use those names
/// still load. `Regular` ("Standard" in Settings) is the default in
/// both dark and light mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiquidPresetName {
    /// No tint at all: every tier at alpha `0.0`, see `hyprnux-ui`'s
    /// `GlassIntensity::Transparent`.
    Transparent,
    /// Known trade-off: unreadable sidebar in dark mode over a white
    /// window (seen in bench screenshots) — not fixed.
    #[serde(alias = "subtle")]
    Clear,
    #[default]
    #[serde(alias = "standard")]
    Regular,
    #[serde(alias = "punchy")]
    Frosted,
}

impl LiquidPresetName {
    /// The user-facing preset name — `"transparent"` / `"clear"` /
    /// `"regular"` / `"frosted"`.
    pub fn as_str(self) -> &'static str {
        match self {
            LiquidPresetName::Transparent => "transparent",
            LiquidPresetName::Clear => "clear",
            LiquidPresetName::Regular => "regular",
            LiquidPresetName::Frosted => "frosted",
        }
    }
}

/// What tints the glass materials.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "mode")]
pub enum BackgroundMode {
    /// One of the shipped presets — see [`LiquidPresetName`].
    LiquidPreset { preset: LiquidPresetName },
    /// A user-chosen tint ("Solid color" in Settings). `color` is
    /// `"#rrggbb"` (same convention as `accentColor`); absent, `""` or an
    /// unparsable string means the current theme's own glass tint, which
    /// differs between dark and light (see
    /// `HyprnuxTheme::default_background_tint`), rather than erroring — see
    /// `HyprnuxTheme::set_background`/`hyprnux-ui`'s `appearance::
    /// parse_hex_color`. `alpha` absent means `1.0`: a solid color is solid
    /// until the user lowers it, the shell's own reading. Both default so a
    /// `{"mode": "custom"}` missing one of them still applies instead of
    /// dropping the whole `background` back to the preset.
    Custom {
        #[serde(default)]
        color: String,
        #[serde(default = "solid_alpha")]
        alpha: f32,
    },
}

/// [`BackgroundMode::Custom`]'s `alpha` when absent: fully opaque.
fn solid_alpha() -> f32 {
    1.0
}

/// From this `alpha` up, a "Solid color" background decides the light/dark
/// scheme ([`solid_color_scheme`]): the color covers at least half of what
/// shows behind the text, so the text has to be readable on it.
pub const SOLID_COLOR_SCHEME_MIN_ALPHA: f32 = 0.5;

/// The relative luminance where white and black text have the same WCAG
/// contrast on a color: `sqrt(1.05 * 0.05) - 0.05`. Below it white text
/// reads better (a dark color), above it black text does.
pub const INK_CROSSOVER_LUMINANCE: f32 = 0.179_129;

/// The scheme (`true` = dark) an app renders in with a "Solid color"
/// background of `color` at `alpha`, when the theme asks for
/// `requested_dark`. Below [`SOLID_COLOR_SCHEME_MIN_ALPHA`] the
/// backdrop still dominates and the requested scheme stands. From it up,
/// the color decides: a dark color (luminance under
/// [`INK_CROSSOVER_LUMINANCE`]) renders dark, a light one light, so light
/// mode on a navy solid color gets light text instead of dark text on
/// navy. The shell mirrors this rule for its own surfaces (see
/// `docs/appearance-schema.md`'s `background` row).
pub fn solid_color_scheme(requested_dark: bool, color: Rgba, alpha: f32) -> bool {
    if alpha < SOLID_COLOR_SCHEME_MIN_ALPHA {
        requested_dark
    } else {
        color.relative_luminance() < INK_CROSSOVER_LUMINANCE
    }
}

impl BackgroundMode {
    /// The scheme (`true` = dark) this background renders in when the theme
    /// asks for `requested_dark`: [`solid_color_scheme`] for a `Custom`
    /// background with a parsable `color`, `requested_dark` otherwise (a
    /// preset, or a `Custom` without a color, which then uses the requested
    /// scheme's own glass tint). The color is parsed and the alpha clamped
    /// once, by [`crate::surface::SolidBackground::from_mode`], the same
    /// resolution `hyprnux-ui`'s theme renders from.
    pub fn scheme(&self, requested_dark: bool) -> bool {
        crate::surface::SolidBackground::from_mode(self)
            .map_or(requested_dark, |solid| solid.scheme(requested_dark))
    }
}

impl Default for BackgroundMode {
    fn default() -> Self {
        BackgroundMode::LiquidPreset {
            preset: LiquidPresetName::default(),
        }
    }
}

// ============================================================================
// Enums shared with `hyprnux-ui`'s own component/token types. These five
// are defined here — rather than in `hyprnux-ui`'s `components`/`tokens`
// modules — because [`Appearance`] itself stores them directly, and
// `Appearance` must not depend on `hyprnux-ui`. Every inherent `impl` on any
// of them is iced-free (see [`TextLegibility`]'s below, the only one that
// has one), so they are defined whole, methods included — no extension
// trait is needed. `hyprnux-ui`'s `components::layout`/
// `components::window_chrome`/`tokens::colors` modules `pub use` these
// instead of defining them, so every path (`hyprnux_ui::components::
// NavStyle`, `hyprnux_ui::tokens::colors::TextLegibility`, …) resolves for
// `hyprnux-ui`'s own code and for every consumer.
// ============================================================================

/// How a composed shell's sidebar/rail and content column meet the window
/// glass and each other. Orthogonal to which nav element occupies the
/// `sidebar` slot (the 240px full sidebar vs. the 72px icon rail — see
/// [`NavStyle`]). Persisted as [`Appearance::shell_composition`] and
/// resolved onto the theme by `hyprnux-ui`'s
/// `HyprnuxTheme::apply_appearance`/exposed via `HyprnuxTheme::shell_layout`
/// — also wired through the showcase's `--composition` QA flag as a CLI
/// override, for A/B screenshotting. **All three compositions are
/// user-selectable (Design System settings); `Flush` is the default** — see
/// `hyprnux-ui`'s CONTRIBUTING.md shell-composition legend for the bench
/// screenshots behind the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellComposition {
    #[default]
    Flush,
    Card,
    Panels,
}

/// Which element occupies the sidebar/rail slot — orthogonal to
/// [`ShellComposition`] (which decides how that element meets the content
/// column). Persisted as [`Appearance::navigation_style`] and resolved onto
/// the theme by `hyprnux-ui`'s `HyprnuxTheme::apply_appearance`/exposed via
/// `HyprnuxTheme::shell_layout` — also wired through the showcase's `--nav`
/// QA flag as a CLI override. **Both styles are user-selectable (Design
/// System settings); `Sidebar` is the default** — see `hyprnux-ui`'s
/// CONTRIBUTING.md `--nav`/`--composition` legend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NavStyle {
    #[default]
    Sidebar,
    Rail,
}

/// When the custom title-bar chrome strip renders at all.
///
/// Doubles as [`Appearance::window_controls`] — serialized lowercase
/// (`"always"`/`"auto"`/`"hidden"`) to match this codebase's JSON-enum
/// convention (see `hyprnux-shell/config/default.json`'s
/// `"floatingStyle"`/`"barPosition"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChromeVisibility {
    /// Chrome strip always renders.
    Always,
    /// Chrome strip renders only while the window is floating. Tiled
    /// windows (the default, majority state) get zero title-bar chrome.
    #[default]
    Auto,
    /// Chrome strip never renders — close/float/pin/fullscreen are
    /// reachable only via compositor keybinds.
    Hidden,
}

/// Which visual family the window-controls cluster renders as.
/// Every style honors the same chrome action/state contract and draws
/// every glyph as centered vector geometry; where it sits is
/// [`WindowControlsSide`]. Persisted as [`Appearance::window_controls_style`]
/// and resolved onto the theme by `hyprnux-ui`'s `HyprnuxTheme::
/// apply_appearance`; the showcase's `--chrome-style` QA flag overrides the
/// cascade on top, for A/B screenshotting. An unknown value loads as the
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChromeStyle {
    /// A thin grab bar at the window's top edge, doubling as the drag
    /// handle; hovering its zone reveals the [`Self::Dots`] in place. The
    /// zone is exactly the dots' own, so nothing moves on hover. **The
    /// shipped default.**
    #[default]
    Handle,
    /// Four separate circles (fullscreen, pin, float, close), idle
    /// neutral, colored on hover, macOS-traffic-light-adjacent.
    Dots,
    /// A "•••" badge opening a small glass popover menu, one row per
    /// action with its keybind hint.
    Menu,
    /// No window controls at all; the keybinds still work.
    None,
}

/// How the SUPER key shows on a keycap (`superKeyStyle`), read by
/// hyprnux-ui's `components::keycaps` (the shell's keycaps are to follow).
/// Every other key keeps its word. An unknown value loads as the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuperKeyStyle {
    /// The word (`Super`, translated by the caller's labels).
    Text,
    /// The ⌘ glyph.
    Command,
    /// The Hyprnux drop. **The shipped default.**
    #[default]
    Hyprnux,
    /// A penguin.
    Tux,
    /// Four squares in a grid (a generic "windows" key, no brand).
    WindowGlyph,
}

/// How a secondary button is drawn (`secondaryButtonStyle`), read by
/// hyprnux-ui's buttons and, through desktop-sync, the GTK and Qt themes
/// (which know only flat and raised: glass reads as raised there). An
/// unknown value loads as the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecondaryButtonStyle {
    /// A tinted fill with a hairline, at the control's own corner. **The
    /// shipped default.**
    #[default]
    Flat,
    /// A pill lifted off the page by a soft shadow.
    Raised,
    /// A pill of the compositor's own glass; [`Self::Raised`] wherever that
    /// glass isn't available.
    Glass,
}

/// The alpha of the [`ChromeStyle::Handle`] bar (its color is the theme's
/// secondary text): hyprnux-ui draws it, and desktop-sync hands it to the
/// GTK/Qt themes (`controlsHandle`), so both read this one value.
pub const HANDLE_BAR_ALPHA: f32 = 0.4;

/// Where the window controls sit along the window's top edge. Only
/// [`ChromeStyle::Handle`] can be centered: the other styles read
/// [`Self::Center`] as [`Self::Right`]. An unknown value loads as the
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowControlsSide {
    /// The window's top-left corner, close first (macOS).
    Left,
    /// The handle centered over the content (the window's right pane).
    /// **The shipped default.**
    #[default]
    Center,
    /// The window's top-right corner, close last.
    Right,
}

impl WindowControlsSide {
    /// The side `style` actually uses: only the handle is ever centered,
    /// the other styles take the right corner instead.
    pub fn for_style(self, style: ChromeStyle) -> Self {
        match (style, self) {
            (ChromeStyle::Handle, side) => side,
            (_, Self::Center) => Self::Right,
            (_, side) => side,
        }
    }

    /// Whether the controls sit in the window's left corner, where close
    /// comes first.
    pub fn is_left(self) -> bool {
        self == Self::Left
    }
}

/// The GTK/GNOME decoration layout (`gtk-decoration-layout`,
/// `org.gnome.desktop.wm.preferences button-layout`) for these window
/// control settings, the one table desktop-sync and the portal
/// share. GTK draws its own title buttons, so only what it can express
/// carries over:
///
/// - `":"` (no buttons) when `visibility` is [`ChromeVisibility::Hidden`]
///   or `style` is [`ChromeStyle::None`];
/// - else maximize and close, close outermost, at the window's left or
///   right ([`WindowControlsSide::is_left`]; GTK can't center them, so a
///   centered handle takes the right corner), the same order as
///   hyprnux-ui's own dots. No minimize: Hyprland has none,
///   it would be a button that does nothing. Maximize is honored (Hyprland
///   maximizes the window);
/// - [`ChromeVisibility::Auto`] (while floating only) shows them: the
///   layout is global, GTK can't follow one window's floating state.
///
/// The style's look (dots, a dimmed handle) is the GTK theme's CSS.
pub fn gtk_decoration_layout(
    visibility: ChromeVisibility,
    style: ChromeStyle,
    side: WindowControlsSide,
) -> &'static str {
    if visibility == ChromeVisibility::Hidden || style == ChromeStyle::None {
        ":"
    } else if side.is_left() {
        "close,maximize:"
    } else {
        ":maximize,close"
    }
}

/// Which light-mode "muted ink" tuning `hyprnux-ui`'s
/// `SemanticColors::light_tuned` resolves to. The shipped `text_secondary`/
/// `text_tertiary`/`text_disabled` scale is tuned only to clear a 3:1
/// AA-large floor against a synthetic mid-gray backdrop stand-in — not
/// against the real hyprglass light preset's own brightness/tint wash.
/// Measured against real screenshots, that wash collapses the muted-ink
/// scale to 1.5-3.6:1 in light mode specifically (dark mode's wash darkens
/// instead of brightens, so it never fights an already-dark ink the same
/// way).
///
/// `Standard` is the shipped default — nothing changes unless a consumer
/// opts in. `Enhanced` and `Maximum` are the two recommended alternatives,
/// selectable end-to-end via [`Appearance::text_legibility`] (persisted,
/// `hyprnux-settings`/shell-facing) and the showcase's `--text-legibility`
/// QA flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextLegibility {
    /// The baseline values. Default until the user picks something else.
    #[default]
    Standard,
    /// Darkens `text_secondary`/`text_tertiary`/`text_disabled` in light
    /// mode (~2.5x) so they hold AA-large headroom against the brightness
    /// wash. Cheapest fix, visible hue shift on every light-mode
    /// secondary/tertiary text.
    Enhanced,
    /// `Enhanced`'s darkened scale, with `Thin`/`Recessed` text (sidebar
    /// nav labels, the disclosure header) also routed through an opaque
    /// backplate instead of sitting directly on translucent glass —
    /// removes the app's own ~60%-backdrop leak on those surfaces
    /// specifically, on top of the darkened ink. The recommended
    /// combination.
    Maximum,
}

impl TextLegibility {
    /// `true` for either enhanced variant — both darken the muted-ink
    /// scale; they differ only in whether `Thin`/`Recessed` text also gets
    /// an opaque backplate.
    pub fn darkens_text(self) -> bool {
        !matches!(self, TextLegibility::Standard)
    }

    /// `true` only for the variant that also backplates `Thin`/`Recessed`
    /// text (sidebar labels, the disclosure header) — see `hyprnux-ui`'s
    /// `components::layout::nav_item`/`components::disclosure::disclosure`.
    pub fn backplates_recessed_text(self) -> bool {
        matches!(self, TextLegibility::Maximum)
    }
}

/// Three-tier override precedence for one appearance axis: an explicit CLI
/// flag wins outright, then a session override (e.g. a sidebar toggle the
/// user clicked at runtime) if the CLI didn't set one, else whatever the
/// config cascade itself resolved. `cli`/`session` are `None` when that
/// layer never touched this axis — a CLI flag that was never passed, or a
/// toggle the user never clicked.
///
/// Pure and side-effect-free on purpose: a consumer's own
/// `resolve_and_apply`-style method (see the showcase's `main.rs`) calls it,
/// so the precedence itself is unit-testable without constructing a
/// `HyprnuxTheme`/`Appearance` at all. It prevents a real bug: re-deriving
/// every value from the cascade + CLI on every
/// `AppearanceChanged`/`SystemColorSchemeChanged` reload silently discards
/// whatever a sidebar toggle (Blur/Glass/Glass intensity/Contrast/theme)
/// had just set — and those reloads aren't rare edge cases:
/// `hyprnux-ui`'s `appearance::watch::subscription` watches a whole
/// directory, not just this app's own config file, so *any* sibling file
/// write re-triggers one, and the day/night subscription can legitimately
/// re-announce its current value too.
pub fn resolve_override<T>(cli: Option<T>, session: Option<T>, cascade: T) -> T {
    cli.or(session).unwrap_or(cascade)
}

#[cfg(test)]
mod resolve_override_tests {
    use super::resolve_override;

    #[test]
    fn cli_wins_over_everything() {
        assert_eq!(resolve_override(Some(1), Some(2), 3), 1);
    }

    #[test]
    fn session_wins_when_no_cli() {
        assert_eq!(resolve_override(None, Some(2), 3), 2);
    }

    #[test]
    fn cascade_wins_when_neither_cli_nor_session_set() {
        assert_eq!(resolve_override(None, None, 3), 3);
    }
}

/// `$XDG_STATE_HOME/hyprnux/appearance-state.json`, falling back to
/// `$HOME/.local/state/hyprnux/appearance-state.json` — where
/// [`publish_contrast`] keeps the derived contrast score (`hyprnux-ui`'s
/// `contrast::score`). Separate from
/// [`cascade`]'s preferences tiers on purpose: this value is *computed*,
/// never user-set. It sits next to `palette.json`, in a directory
/// `hyprnux-ui`'s `appearance::watch::subscription` does watch, and that
/// watch skips it by name: writing it never reloads the
/// preferences.
pub fn state_path() -> Option<std::path::PathBuf> {
    Some(state_home()?.join("hyprnux").join("appearance-state.json"))
}

/// `$XDG_STATE_HOME` per the XDG spec ([`crate::xdg::state_home`]: an
/// empty or relative value is ignored, `~/.local/state` applies), `None`
/// when the home folder is unknown too (never a shared stand-in) — the
/// shared resolution [`state_path`] and
/// `hyprnux-ui`'s `appearance::palette::palette_path` both build
/// on, so the two state files can't drift on which directory "the state
/// home" means. `pub` so `hyprnux-ui`'s `appearance::palette` module can
/// build `palette_path()` from it.
pub fn state_home() -> Option<std::path::PathBuf> {
    crate::xdg::state_home()
}

/// How the worst-case contrast fares against WCAG (`hyprnux-ui`'s
/// `contrast::score`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContrastVerdict {
    /// Every audited text passes AA and the worst reaches 7:1.
    Aaa,
    /// Every audited text passes AA.
    Aa,
    /// Some audited text is under AA.
    Fail,
}

impl ContrastVerdict {
    /// The value written as `contrastVerdict`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Aaa => "aaa",
            Self::Aa => "aa",
            Self::Fail => "fail",
        }
    }
}

/// The ratio [`publish_contrast`] writes as `contrastRatio`: cut down to
/// one decimal, never shown above what was measured (6.96 is 6.9). A
/// reader that shows a ratio it measured itself shows this one.
pub fn published_ratio(ratio: f32) -> f64 {
    f64::from((ratio * 10.0).floor()) / 10.0
}

/// Writes one score to the state file ([`state_path`]) in one write, only
/// when something changed, so an unchanged score costs no write:
/// `contrastRatio` ([`published_ratio`]) and `contrastVerdict`
/// ([`ContrastVerdict::as_str`]). A reader formats the number for its
/// region and words the verdict in its language. The appearance watchers
/// ignore this file ([`state_path`]). With no home folder known, refuses
/// with `NotFound` and writes nothing.
pub fn publish_contrast(ratio: f32, verdict: ContrastVerdict) -> std::io::Result<()> {
    let ratio = published_ratio(ratio);
    let path = state_path().ok_or_else(cascade::no_home)?;
    let mut root = cascade::read_json_object(&path);
    if root.get("contrastRatio").and_then(|v| v.as_f64()) == Some(ratio)
        && root.get("contrastVerdict").and_then(|v| v.as_str()) == Some(verdict.as_str())
    {
        return Ok(());
    }
    root["contrastRatio"] = serde_json::json!(ratio);
    root["contrastVerdict"] = serde_json::Value::String(verdict.as_str().to_string());
    cascade::write_json_atomically(&path, &root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(color: &str, alpha: f32) -> BackgroundMode {
        BackgroundMode::Custom {
            color: color.to_string(),
            alpha,
        }
    }

    /// Light mode on an opaque navy gets the dark scheme (light text), dark
    /// mode on an opaque pale color the light one.
    #[test]
    fn an_opaque_solid_color_decides_the_scheme() {
        assert!(custom("#16213E", 1.0).scheme(false));
        assert!(!custom("#F2EFE6", 1.0).scheme(true));
        assert!(custom("#16213E", 1.0).scheme(true));
        assert!(!custom("#F2EFE6", 1.0).scheme(false));
    }

    #[test]
    fn a_see_through_solid_color_keeps_the_requested_scheme() {
        assert!(!custom("#16213E", 0.3).scheme(false));
        assert!(custom("#F2EFE6", 0.3).scheme(true));
        assert!(custom("#16213E", SOLID_COLOR_SCHEME_MIN_ALPHA).scheme(false));
    }

    #[test]
    fn a_preset_or_a_colorless_solid_color_keeps_the_requested_scheme() {
        assert!(!BackgroundMode::default().scheme(false));
        assert!(BackgroundMode::default().scheme(true));
        assert!(!custom("", 1.0).scheme(false));
        assert!(custom("not-a-color", 1.0).scheme(true));
    }

    /// Runs `docs/solid-scheme-vectors.json` (generated from the rule by
    /// `docs/solid-scheme-vectors.py`, shared with the shell's parity test)
    /// through [`BackgroundMode::scheme`], each `background` deserialized
    /// the way `appearance.json` is.
    #[test]
    fn solid_scheme_vectors_match() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../docs/solid-scheme-vectors.json"))
                .expect("vectors parse");
        assert_eq!(
            file["minAlpha"].as_f64(),
            Some(SOLID_COLOR_SCHEME_MIN_ALPHA as f64)
        );
        let crossover = file["crossoverLuminance"].as_f64().expect("crossover");
        assert!((crossover - INK_CROSSOVER_LUMINANCE as f64).abs() < 1e-6);
        let vectors = file["vectors"].as_array().expect("vectors");
        assert!(!vectors.is_empty());
        for v in vectors {
            let name = v["name"].as_str().expect("name");
            let background: BackgroundMode =
                serde_json::from_value(v["background"].clone()).expect(name);
            let requested_dark = v["theme"] == "dark";
            let expected_dark = v["expected"] == "dark";
            assert_eq!(background.scheme(requested_dark), expected_dark, "{name}");
        }
    }

    /// The crossover is where white and black text tie on WCAG contrast.
    #[test]
    fn ink_crossover_is_where_white_and_black_tie() {
        let l = INK_CROSSOVER_LUMINANCE;
        let on_white_ink = 1.05 / (l + 0.05);
        let on_black_ink = (l + 0.05) / 0.05;
        assert!((on_white_ink - on_black_ink).abs() < 1e-3);
    }

    #[test]
    fn default_matches_embedded_default_json() {
        // The embedded default tier must deserialize to exactly
        // `Appearance::default()` — the embedded tier is the canonical
        // default, not a second, possibly-drifted copy of it. Read from the
        // file itself: `cascade::default_value` prefers an installed
        // `/usr/share` copy, which would make the test depend on the machine.
        let from_json: Appearance = serde_json::from_str(include_str!("appearance/default.json"))
            .expect("embedded default parses");
        assert_eq!(from_json, Appearance::default());
    }

    /// A key missing from an installed default file takes its serde
    /// default, not `default.json`'s value (the installed file replaces the
    /// embedded one, it isn't merged into it). Both must agree on every key,
    /// so an older installed file can't change a default unnoticed; and
    /// `default.json` lists every key, so none is left to serde alone.
    #[test]
    fn serde_defaults_match_default_json_key_by_key() {
        let embedded: serde_json::Value =
            serde_json::from_str(include_str!("appearance/default.json")).unwrap();
        let from_empty: Appearance = serde_json::from_str("{}").unwrap();
        let serde_defaults = serde_json::to_value(&from_empty).unwrap();
        // Kept in the file and read outside serde. `background.alpha` is for Settings, read by
        // nothing in preset mode: the leaf merge hands a settings UI `1.0` when the user
        // switches to a custom color (appearance-schema.md, `background`). `glass` is read by
        // `cascade::deserialize_tolerant` into the looks fields.
        const OUTSIDE_SERDE: [&str; 2] = [
            ".background.alpha: unknown to serde",
            ".glass: unknown to serde",
        ];
        let mismatches: Vec<String> = json_differences("", &serde_defaults, &embedded)
            .into_iter()
            .filter(|mismatch| !OUTSIDE_SERDE.contains(&mismatch.as_str()))
            .collect();
        assert!(
            mismatches.is_empty(),
            "serde default vs default.json: {mismatches:#?}"
        );
    }

    /// Where `a` and `b` differ, as JSON paths. Numbers compare as `f32`
    /// (`14` in the file, `14.0` from an `f32`).
    fn json_differences(path: &str, a: &serde_json::Value, b: &serde_json::Value) -> Vec<String> {
        use serde_json::Value;
        match (a, b) {
            (Value::Object(a), Value::Object(b)) => {
                let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
                keys.sort();
                keys.dedup();
                keys.into_iter()
                    .flat_map(|key| {
                        let at = format!("{path}.{key}");
                        match (a.get(key), b.get(key)) {
                            (Some(a), Some(b)) => json_differences(&at, a, b),
                            (Some(_), None) => vec![format!("{at}: missing from default.json")],
                            (None, Some(_)) => vec![format!("{at}: unknown to serde")],
                            (None, None) => Vec::new(),
                        }
                    })
                    .collect()
            }
            // As `f32`, the fields' own type: `0.85` from the file and
            // `0.8500000238` back from serde are the same value.
            (Value::Number(a), Value::Number(b))
                if a.as_f64().map(|n| n as f32) == b.as_f64().map(|n| n as f32) =>
            {
                Vec::new()
            }
            _ if a == b => Vec::new(),
            _ => vec![format!("{path}: serde {a}, default.json {b}")],
        }
    }

    /// `ALL` lists each variant once, and `name` is its serde name.
    #[test]
    fn every_color_scheme_variant_is_listed_once_under_its_serde_name() {
        let names: Vec<&str> = ColorSchemeVariant::ALL.iter().map(|v| v.name()).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ColorSchemeVariant::ALL.len());
        for variant in ColorSchemeVariant::ALL {
            assert_eq!(
                serde_json::to_value(variant).unwrap(),
                serde_json::Value::from(variant.name())
            );
        }
    }

    /// The unknown `centerLeft`/`centerRight` values load as the default,
    /// with no migration.
    #[test]
    fn a_retired_window_controls_side_loads_as_the_default() {
        for retired in ["centerLeft", "centerRight"] {
            let mut value = serde_json::to_value(Appearance::default()).unwrap();
            value["windowControlsSide"] = retired.into();
            value["roundness"] = 0.25.into();
            let loaded = cascade::deserialize_tolerant(value);
            assert_eq!(loaded.window_controls_side, WindowControlsSide::Center);
            assert_eq!(loaded.roundness, 0.25, "the other keys are kept");
        }
    }

    /// The decoration layout table.
    #[test]
    fn gtk_decoration_layout_follows_the_window_control_settings() {
        use ChromeStyle as S;
        use ChromeVisibility as V;
        use WindowControlsSide as Side;
        assert_eq!(gtk_decoration_layout(V::Hidden, S::Dots, Side::Right), ":");
        assert_eq!(gtk_decoration_layout(V::Always, S::None, Side::Left), ":");
        assert_eq!(
            gtk_decoration_layout(V::Auto, S::Handle, Side::Center),
            ":maximize,close"
        );
        assert_eq!(
            gtk_decoration_layout(V::Always, S::Dots, Side::Right),
            ":maximize,close"
        );
        assert_eq!(
            gtk_decoration_layout(V::Always, S::Menu, Side::Left),
            "close,maximize:"
        );
        assert_eq!(
            gtk_decoration_layout(V::Auto, S::Handle, Side::Left),
            "close,maximize:"
        );
    }

    #[test]
    fn round_trips_through_json() {
        let a = Appearance {
            theme: ThemeMode::Dark,
            background: BackgroundMode::Custom {
                color: "#4D8FEB".into(),
                alpha: 0.5,
            },
            roundness: 0.0,
            window_controls: ChromeVisibility::Always,
            show_window_title: true,
            show_app_menus: false,
            window_controls_style: ChromeStyle::Menu,
            window_controls_side: WindowControlsSide::Left,
            super_key_style: SuperKeyStyle::WindowGlyph,
            secondary_button_style: SecondaryButtonStyle::Glass,
            navigation_style: NavStyle::Rail,
            shell_composition: ShellComposition::Panels,
            text_legibility: TextLegibility::Maximum,
            reduce_motion: true,
            accent_color: Some("#112233".into()),
            fonts: FontPrefs {
                family: "Inter".into(),
                mono: "Fira Code".into(),
                small: "Marfa".into(),
                menu: "Marfa".into(),
                window_title: "Marfa".into(),
                scale: 1.2,
                sizes: FontSizes {
                    body: 15.0,
                    caption: 13.0,
                    heading: 18.0,
                    mono: 14.0,
                    menu: 15.0,
                    window_title: 18.0,
                },
            },
            ..Appearance::default()
        };

        let json = serde_json::to_string(&a).expect("serialize");
        let back: Appearance = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(a, back);
    }

    #[test]
    fn camel_case_keys_are_flat() {
        let json = serde_json::to_value(Appearance::default()).unwrap();
        let obj = json.as_object().unwrap();
        for key in [
            "theme",
            "themeSchedule",
            "background",
            "increaseContrast",
            "reduceTransparency",
            "reduceMotion",
            "roundness",
            "windowControls",
            "showWindowTitle",
            "showAppMenus",
            "windowControlsStyle",
            "windowControlsSide",
            "superKeyStyle",
            "secondaryButtonStyle",
            "navigationStyle",
            "shellComposition",
            "textLegibility",
            "accentColor",
            "colorScheme",
            "fontFamily",
            "fontFamilyMono",
            "fontFamilySmall",
            "fontFamilyMenu",
            "fontFamilyWindowTitle",
            "textScale",
            "fontSizes",
        ] {
            assert!(obj.contains_key(key), "missing key {key}");
        }
        assert!(
            !obj.contains_key("contrastRatio"),
            "the contrast score lives in the state file, not a preference"
        );
        assert!(
            !obj.contains_key("fonts"),
            "fonts must flatten, not nest under its own key"
        );
        assert!(
            !obj.contains_key("palette"),
            "palette is derived state (hyprnux-palette's own output file), never a preference"
        );
    }

    #[test]
    fn color_scheme_defaults_to_accent_tonal_spot() {
        assert_eq!(
            Appearance::default().color_scheme,
            ColorSchemeConfig {
                source: ColorSchemeSource::Accent,
                variant: ColorSchemeVariant::TonalSpot,
            }
        );
        let json = serde_json::to_value(ColorSchemeConfig::default()).unwrap();
        assert_eq!(json["source"], "accent");
        assert_eq!(json["variant"], "tonalSpot");
    }

    #[test]
    fn color_scheme_variant_serializes_camel_case_and_round_trips() {
        for (variant, name) in [
            (ColorSchemeVariant::TonalSpot, "tonalSpot"),
            (ColorSchemeVariant::Vibrant, "vibrant"),
            (ColorSchemeVariant::Expressive, "expressive"),
            (ColorSchemeVariant::Fidelity, "fidelity"),
            (ColorSchemeVariant::Content, "content"),
            (ColorSchemeVariant::FruitSalad, "fruitSalad"),
            (ColorSchemeVariant::Rainbow, "rainbow"),
            (ColorSchemeVariant::Neutral, "neutral"),
            (ColorSchemeVariant::Monochrome, "monochrome"),
        ] {
            assert_eq!(serde_json::to_value(variant).unwrap(), name);
            assert_eq!(
                serde_json::from_str::<ColorSchemeVariant>(&format!("\"{name}\"")).unwrap(),
                variant
            );
        }
    }

    #[test]
    fn color_scheme_source_serializes_camel_case() {
        assert_eq!(
            serde_json::to_value(ColorSchemeSource::Accent).unwrap(),
            "accent"
        );
        assert_eq!(
            serde_json::to_value(ColorSchemeSource::Wallpaper).unwrap(),
            "wallpaper"
        );
    }

    #[test]
    fn appearance_round_trips_without_palette_field() {
        // `palette` is `#[serde(skip)]` — round-tripping through JSON must
        // never fail just because it's non-`Default`-shaped in memory, and
        // must always come back `None` (nothing serializes it, so nothing
        // can deserialize it back either).
        let a: Appearance = Appearance {
            palette: None,
            ..Appearance::default()
        };
        let json = serde_json::to_string(&a).unwrap();
        let back: Appearance = serde_json::from_str(&json).unwrap();
        assert_eq!(back.palette, None);
        assert_eq!(a, back);
    }

    #[test]
    fn with_palette_carries_every_other_field_over() {
        let a = Appearance {
            roundness: 0.3,
            accent_color: Some("#112233".into()),
            ..Appearance::default()
        };
        let with_marker = a.clone().with_palette(Some("a palette"));
        assert_eq!(with_marker.palette, Some("a palette"));
        assert_eq!(with_marker.roundness, a.roundness);
        assert_eq!(with_marker.accent_color, a.accent_color);
    }

    #[test]
    fn background_mode_tag_shape() {
        let preset = serde_json::to_value(BackgroundMode::LiquidPreset {
            preset: LiquidPresetName::Frosted,
        })
        .unwrap();
        assert_eq!(preset["mode"], "liquidPreset");
        assert_eq!(preset["preset"], "frosted");

        let custom = serde_json::to_value(BackgroundMode::Custom {
            color: "#000000".into(),
            alpha: 1.0,
        })
        .unwrap();
        assert_eq!(custom["mode"], "custom");
        assert_eq!(custom["color"], "#000000");
    }

    /// A `custom` background missing `color` or `alpha` still applies: the
    /// color falls back to the theme tint (`""`), the alpha to opaque.
    #[test]
    fn custom_background_defaults_missing_color_and_alpha() {
        let only_mode: BackgroundMode =
            serde_json::from_value(serde_json::json!({"mode": "custom"})).unwrap();
        assert_eq!(
            only_mode,
            BackgroundMode::Custom {
                color: String::new(),
                alpha: 1.0
            }
        );
        let only_color: BackgroundMode =
            serde_json::from_value(serde_json::json!({"mode": "custom", "color": "#336699"}))
                .unwrap();
        assert_eq!(
            only_color,
            BackgroundMode::Custom {
                color: "#336699".into(),
                alpha: 1.0
            }
        );
    }

    #[test]
    fn tolerates_missing_keys() {
        // A partial object — only `theme` set — must still deserialize,
        // with every other field falling back to its own default.
        let partial: Appearance = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(partial.theme, ThemeMode::Light);
        assert_eq!(partial.roundness, Appearance::default().roundness);
        assert_eq!(partial.background, Appearance::default().background);
        assert_eq!(partial.fonts, Appearance::default().fonts);
    }

    #[test]
    fn tolerates_empty_object() {
        let empty: Appearance = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, Appearance::default());
    }

    #[test]
    fn clamps_out_of_range_roundness() {
        let a = Appearance {
            roundness: 99.0,
            ..Appearance::default()
        };
        assert_eq!(a.clamped().roundness, 1.5);

        let a = Appearance {
            roundness: -5.0,
            ..Appearance::default()
        };
        assert_eq!(a.clamped().roundness, 0.0);
    }

    #[test]
    fn clamps_out_of_range_custom_alpha() {
        let a = Appearance {
            background: BackgroundMode::Custom {
                color: "#ffffff".into(),
                alpha: 3.0,
            },
            ..Appearance::default()
        };
        let clamped = a.clamped();
        match clamped.background {
            BackgroundMode::Custom { alpha, .. } => assert_eq!(alpha, 1.0),
            _ => panic!("expected Custom"),
        }
    }

    #[test]
    fn clamps_out_of_range_text_scale() {
        let a = Appearance {
            fonts: FontPrefs {
                scale: 5.0,
                ..FontPrefs::default()
            },
            ..Appearance::default()
        };
        assert_eq!(a.clamped().fonts.scale, 2.0);

        let a = Appearance {
            fonts: FontPrefs {
                scale: 0.1,
                ..FontPrefs::default()
            },
            ..Appearance::default()
        };
        assert_eq!(a.clamped().fonts.scale, 0.9);
    }

    #[test]
    fn rounds_and_clamps_font_sizes() {
        let sizes = FontSizes {
            body: 14.4,
            caption: 999.0,
            heading: 0.0,
            mono: 13.6,
            menu: 999.0,
            window_title: 0.0,
        }
        .clamped();
        assert_eq!(sizes.body, 14.0);
        assert_eq!(sizes.caption, 18.0);
        assert_eq!(sizes.heading, 12.0);
        assert_eq!(sizes.mono, 14.0);
        assert_eq!(sizes.menu, 24.0);
        assert_eq!(sizes.window_title, 10.0);
    }

    #[test]
    fn liquid_preset_name_accepts_legacy_names() {
        assert_eq!(
            serde_json::from_str::<LiquidPresetName>("\"subtle\"").unwrap(),
            LiquidPresetName::Clear
        );
        assert_eq!(
            serde_json::from_str::<LiquidPresetName>("\"standard\"").unwrap(),
            LiquidPresetName::Regular
        );
        assert_eq!(
            serde_json::from_str::<LiquidPresetName>("\"punchy\"").unwrap(),
            LiquidPresetName::Frosted
        );
    }

    #[test]
    fn liquid_preset_name_as_str_round_trips() {
        for name in [
            LiquidPresetName::Clear,
            LiquidPresetName::Regular,
            LiquidPresetName::Frosted,
        ] {
            let json = format!("\"{}\"", name.as_str());
            assert_eq!(
                serde_json::from_str::<LiquidPresetName>(&json).unwrap(),
                name
            );
        }
    }

    #[test]
    fn text_legibility_serializes_lowercase() {
        for (variant, name) in [
            (TextLegibility::Standard, "standard"),
            (TextLegibility::Enhanced, "enhanced"),
            (TextLegibility::Maximum, "maximum"),
        ] {
            assert_eq!(serde_json::to_value(variant).unwrap(), name);
            assert_eq!(
                serde_json::from_str::<TextLegibility>(&format!("\"{name}\"")).unwrap(),
                variant
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn contrast_score_state_round_trips_through_a_temp_dir() {
        // A test's own folder, never the real `~/.local/state`.
        let scratch = crate::testing::ScratchDir::new("appearance-state");
        let dir = scratch.path();

        let _env = crate::testing::env_lock();

        unsafe { std::env::set_var("XDG_STATE_HOME", dir.to_str().unwrap()) };

        assert_eq!(
            cascade::read_json_object(&state_path().unwrap()),
            serde_json::json!({})
        );

        // The ratio and verdict in one write; the ratio cut down to one
        // decimal, never shown above what was measured.
        for (ratio, verdict, shown) in [
            (4.249, ContrastVerdict::Aa, 4.2),
            (4.2, ContrastVerdict::Aa, 4.2),
            (6.96, ContrastVerdict::Aa, 6.9),
            (7.0, ContrastVerdict::Aaa, 7.0),
        ] {
            publish_contrast(ratio, verdict).unwrap();
            let root = cascade::read_json_object(&state_path().unwrap());
            assert_eq!(root["contrastRatio"], serde_json::json!(shown), "{ratio}");
            assert_eq!(root["contrastVerdict"], verdict.as_str());
        }

        unsafe { std::env::remove_var("XDG_STATE_HOME") };
    }

    /// With no home folder known, the contrast score has no place: no
    /// state folder, and publishing refuses with `NotFound`.
    #[cfg(unix)]
    #[test]
    fn with_no_home_the_contrast_score_has_no_place() {
        crate::xdg::without_home(|| {
            assert_eq!(state_home(), None);
            assert_eq!(state_path(), None);
            let error = publish_contrast(4.5, ContrastVerdict::Aa).unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        });
    }

    /// The published ratio is cut down to one decimal, never rounded up.
    #[test]
    fn the_published_ratio_is_cut_down_to_one_decimal() {
        assert_eq!(published_ratio(6.96), 6.9);
        assert_eq!(published_ratio(4.249), 4.2);
        // 4.1 is stored as 4.0999…: still 4.1.
        assert_eq!(published_ratio(4.1), 4.1);
        assert_eq!(published_ratio(7.0), 7.0);
        assert_eq!(published_ratio(21.0), 21.0);
    }

    #[test]
    fn theme_schedule_default_matches_default_json() {
        assert_eq!(
            Appearance::default().theme_schedule,
            ThemeSchedule {
                mode: ScheduleMode::Daynight,
                location: ScheduleLocation::Auto,
                lat: None,
                lon: None,
                custom_start: TimeOfDay::new(19, 0),
                custom_end: TimeOfDay::new(7, 0),
            }
        );
    }

    #[test]
    fn schedule_mode_serializes_camel_case() {
        assert_eq!(
            serde_json::to_value(ScheduleMode::Daynight).unwrap(),
            "daynight"
        );
        assert_eq!(
            serde_json::to_value(ScheduleMode::CustomTimes).unwrap(),
            "customTimes"
        );
    }

    #[test]
    fn schedule_location_round_trips() {
        let auto: ScheduleLocation = serde_json::from_str("\"auto\"").unwrap();
        assert_eq!(auto, ScheduleLocation::Auto);
        assert_eq!(serde_json::to_value(auto).unwrap(), "auto");

        let manual: ScheduleLocation = serde_json::from_str("\"manual\"").unwrap();
        assert_eq!(manual, ScheduleLocation::Manual);
        assert_eq!(serde_json::to_value(manual).unwrap(), "manual");
    }

    #[test]
    fn schedule_location_unknown_string_becomes_auto() {
        let weird: ScheduleLocation = serde_json::from_str("\"somewhere\"").unwrap();
        assert_eq!(weird, ScheduleLocation::Auto);
    }

    #[test]
    fn manual_coordinates_none_when_location_is_auto() {
        let schedule = ThemeSchedule {
            location: ScheduleLocation::Auto,
            lat: Some(48.87),
            lon: Some(2.33),
            ..ThemeSchedule::default()
        };
        assert_eq!(schedule.manual_coordinates(), None);
    }

    #[test]
    fn manual_coordinates_some_when_manual_and_in_range() {
        let schedule = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: Some(48.87),
            lon: Some(2.33),
            ..ThemeSchedule::default()
        };
        assert_eq!(schedule.manual_coordinates(), Some((48.87, 2.33)));
    }

    #[test]
    fn manual_coordinates_none_when_a_coordinate_is_missing() {
        let missing_lon = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: Some(48.87),
            lon: None,
            ..ThemeSchedule::default()
        };
        assert_eq!(missing_lon.manual_coordinates(), None);

        let missing_lat = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: None,
            lon: Some(2.33),
            ..ThemeSchedule::default()
        };
        assert_eq!(missing_lat.manual_coordinates(), None);
    }

    #[test]
    fn manual_coordinates_none_when_out_of_range() {
        let over_lat = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: Some(95.0),
            lon: Some(0.0),
            ..ThemeSchedule::default()
        };
        assert_eq!(over_lat.manual_coordinates(), None);

        let over_lon = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: Some(0.0),
            lon: Some(200.0),
            ..ThemeSchedule::default()
        };
        assert_eq!(over_lon.manual_coordinates(), None);
    }

    #[test]
    fn theme_schedule_manual_round_trips_with_lat_lon() {
        let schedule = ThemeSchedule {
            location: ScheduleLocation::Manual,
            lat: Some(48.87),
            lon: Some(2.33),
            ..ThemeSchedule::default()
        };
        let json = serde_json::to_value(schedule).unwrap();
        assert_eq!(json["location"], "manual");
        assert_eq!(json["lat"], 48.87);
        assert_eq!(json["lon"], 2.33);
        let back: ThemeSchedule = serde_json::from_value(json).unwrap();
        assert_eq!(back, schedule);
    }

    #[test]
    fn theme_schedule_auto_omits_lat_lon_when_absent() {
        let json = serde_json::to_value(ThemeSchedule::default()).unwrap();
        assert!(json.get("lat").is_none());
        assert!(json.get("lon").is_none());
    }

    #[test]
    fn time_of_day_round_trips_and_rejects_garbage() {
        let t: TimeOfDay = serde_json::from_str("\"07:05\"").unwrap();
        assert_eq!(t, TimeOfDay::new(7, 5));
        assert_eq!(serde_json::to_value(t).unwrap(), "07:05");
        assert_eq!(t.minutes_since_midnight(), 425);

        assert!(serde_json::from_str::<TimeOfDay>("\"25:00\"").is_err());
        assert!(serde_json::from_str::<TimeOfDay>("\"not-a-time\"").is_err());
    }

    #[test]
    fn theme_schedule_tolerates_missing_keys() {
        let partial: ThemeSchedule =
            serde_json::from_value(serde_json::json!({"mode": "customTimes"})).unwrap();
        assert_eq!(partial.mode, ScheduleMode::CustomTimes);
        assert_eq!(partial.location, ScheduleLocation::Auto);
        assert_eq!(partial.lat, None);
        assert_eq!(partial.lon, None);
        assert_eq!(partial.custom_start, TimeOfDay::new(19, 0));
        assert_eq!(partial.custom_end, TimeOfDay::new(7, 0));
    }
}
