use std::collections::HashMap;

use iced::font::Weight;
use iced::widget::{container, text};
use iced::{Border, Color, Font, Shadow, Theme};

use crate::appearance::{
    Appearance, BackgroundMode, ColorScheme, ColorSchemeSource, FontPrefs, LiquidPresetName,
    Palette,
};
use crate::components::layout::{NavStyle, ShellComposition};
use crate::components::window_chrome::{
    ChromeConfig, ChromeState, ChromeStyle, ChromeVisibility, WindowControlsSide,
};
pub use crate::glass::{LooksConfig, Role};
use crate::internal::colors as internal_colors;
use crate::internal::liquid_glass::LiquidGlassConfig;
use crate::internal::materials;
pub use crate::internal::materials::SurfaceLevel;
use crate::tokens::colors::SemanticColors;
pub use crate::tokens::colors::TextLegibility;
pub use crate::tokens::elevation::Elevation;
use crate::tokens::elevation::{RecessStrength, Shadows};
pub use crate::tokens::glass::{GlassIntensity, MenuMaterial, OverlayGlass};
use crate::tokens::motion::Motion;
use crate::tokens::radii::Radii;
use crate::tokens::sizing::Sizing;
use crate::tokens::spacing::Spacing;
pub use crate::tokens::typography::TitleScaling;
use hyprnux_appearance::appearance::scheme;
use hyprnux_appearance::appearance::{SecondaryButtonStyle, SuperKeyStyle};
use hyprnux_appearance::surface::{self, Material, SolidBackground, SurfaceTier};
// font-scan-allow: importing the vendored-fallback constants for this module's own sanctioned uses below (`FontFamilies::default`, `set_fonts`'s `resolve_family` calls).
use crate::tokens::typography::{Typography, FONT_MONO, FONT_MONO_NAME, FONT_SANS, FONT_SANS_NAME};

mod colors;
mod fonts;
mod glass;
mod shell;
mod styles;
mod surfaces;
#[cfg(test)]
mod tests;
mod tokens;

/// The resolved font faces [`HyprnuxTheme::set_fonts`] derives from
/// `Appearance::fonts` (`FontPrefs`) — see that function's doc for how each
/// one resolves (an empty/unknown request falls back to the vendored
/// default, or to the already-resolved `text` family for the KDE-parity
/// roles — see [`FontPrefs`]'s `""`-means-"same as text" doc).
///
/// Every field is a plain `iced::Font`, ready to pass straight to any
/// primitive's `.font(..)` builder — what every render call site in this
/// crate reaches for instead of the crate-level `FONT_SANS`/`FONT_MONO`
/// constants (`tests/font_scan_guard.rs` keeps it that way).
#[derive(Debug, Clone, Copy)]
pub struct FontFamilies {
    /// Body/UI text — the default for everything, including in-app
    /// titles/headings unless a caller explicitly asks for
    /// [`Self::window_title`].
    pub text: Font,
    /// Monospace — code, paths, config values.
    pub mono: Font,
    /// KDE "Small" — caption/label-sized text.
    pub small: Font,
    /// KDE "Menu" — dropdown/menu rows.
    pub menu: Font,
    /// KDE "Window title" — the in-app window-chrome title.
    pub window_title: Font,
}

impl Default for FontFamilies {
    /// The vendored defaults, matching `FontPrefs::default()` resolved with
    /// no user overrides at all — what [`HyprnuxTheme::new`] starts with,
    /// before any `apply_appearance`/`set_fonts` call.
    fn default() -> Self {
        let text = FONT_SANS; // font-scan-allow: vendored fallback (see this fn's doc)
        let mono = FONT_MONO; // font-scan-allow: vendored fallback (see this fn's doc)
        Self {
            text,
            mono,
            // `small`/`menu`/`window_title` default to the same vendored
            // family as `text` (no separate `FONT_SANS` reference needed) —
            // the pre-`set_fonts` counterpart to `resolve_role_family`'s
            // "`""` means same as text" fallback below.
            small: text,
            menu: text,
            window_title: text,
        }
    }
}

/// Which [`FontFamilies`] role a weighted-font request is for — see
/// [`HyprnuxTheme::font_at_weight`]. One variant per [`FontFamilies`] field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    /// [`FontFamilies::text`].
    Text,
    /// [`FontFamilies::mono`].
    Mono,
    /// [`FontFamilies::small`].
    Small,
    /// [`FontFamilies::menu`].
    Menu,
    /// [`FontFamilies::window_title`].
    WindowTitle,
}

/// Which weights each [`FontFamilies`] role's resolved family actually has
/// a face for — see [`crate::fonts::available_weights`]. Parallel to
/// `FontFamilies` (same five roles), recomputed on every
/// [`HyprnuxTheme::set_fonts`] call so a later apply — after
/// `fonts::load_fonts`'s `Task` finishes loading the vendored DM Sans/
/// JetBrains Mono statics, which can arrive after the theme's first
/// `set_fonts` — picks up their real weight lists instead of freezing an
/// empty answer forever.
///
/// Not `Copy` (each field is a small heap-allocated `Vec`), so — unlike
/// `FontFamilies` — this is never handed out by value; [`HyprnuxTheme::
/// font_at_weight`] only ever reads it behind `&self`, and it's cheap to
/// recompute (a few more font-system-locked scans, apply-time only) rather
/// than clone.
#[derive(Debug, Clone, Default)]
struct FontFamilyWeights {
    text: Vec<Weight>,
    mono: Vec<Weight>,
    small: Vec<Weight>,
    menu: Vec<Weight>,
    window_title: Vec<Weight>,
}

/// Button visual variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Button height/density variant. `Regular` renders at `sizing.control_height`
/// (the default for every standalone button); `Small` is for dense rows
/// (list actions, toolbars) at a fixed 24px — a documented one-off, not a
/// token, since it exists only for this one density case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    #[default]
    Regular,
    Small,
}

impl ButtonSize {
    /// Resolves the button's explicit height in logical px.
    pub fn height(self, theme: &HyprnuxTheme) -> f32 {
        match self {
            ButtonSize::Regular => theme.sizing().control_height,
            ButtonSize::Small => 24.0,
        }
    }
}

/// A button's style closure, boxed: what [`HyprnuxTheme::action_button_style`]
/// returns, since it picks between two styles.
pub type ButtonStyleFn =
    Box<dyn Fn(&Theme, iced::widget::button::Status) -> iced::widget::button::Style>;

/// Mixes two colors by `t` (`0.0` = `a`, `1.0` = `b`), including alpha.
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Slider rail thickness, shared by the enabled and disabled slider styles.
const SLIDER_RAIL_WIDTH: f32 = 4.0;
/// Slider rail corner radius (half the rail width).
const SLIDER_RAIL_RADIUS: f32 = 2.0;
/// Resting slider handle radius (the enabled style scales it on hover/drag).
pub(crate) const SLIDER_HANDLE_RADIUS: f32 = 8.0;

/// Builds a slider [`Style`](iced::widget::slider::Style) from the parts that
/// differ between the enabled (per-status) and disabled looks; the rail
/// geometry and the 1px handle border width are fixed.
fn slider_style_with(
    filled: iced::Background,
    empty: iced::Background,
    handle: iced::Background,
    handle_radius: f32,
    handle_border: Color,
) -> iced::widget::slider::Style {
    iced::widget::slider::Style {
        rail: iced::widget::slider::Rail {
            backgrounds: (filled, empty),
            width: SLIDER_RAIL_WIDTH,
            border: Border {
                radius: SLIDER_RAIL_RADIUS.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
        },
        handle: iced::widget::slider::Handle {
            shape: iced::widget::slider::HandleShape::Circle {
                radius: handle_radius,
            },
            background: handle,
            border_width: 1.0,
            border_color: handle_border,
        },
    }
}

/// Scales a color's alpha by `factor`, leaving RGB untouched.
pub(crate) fn scale_alpha(c: Color, factor: f32) -> Color {
    Color {
        a: c.a * factor,
        ..c
    }
}

/// Resolves `name` via [`crate::fonts::family`] for [`HyprnuxTheme::set_fonts`]'s
/// `text`/`mono` roles, falling back to `(fallback, fallback_name)` — the
/// *vendored* default, not another resolved role — when `name` is empty or
/// not installed. Returns the resolved name alongside the `Font` so the
/// caller can feed it straight to `fonts::set_generic_fallbacks` without
/// re-deriving it.
fn resolve_family(name: &str, fallback: Font, fallback_name: &'static str) -> (Font, String) {
    match crate::fonts::family(name) {
        Some(font) => (font, name.to_string()),
        None => (fallback, fallback_name.to_string()),
    }
}

/// Resolves `name` via [`crate::fonts::family`] for `set_fonts`'s
/// `small`/`menu`/`window_title` roles, falling back to the
/// *already-resolved* `text` family/name (not necessarily the vendored
/// default) when `name` is empty or not installed — the `""`-means-"same
/// as text" convention [`FontPrefs`] documents. Returns the resolved name
/// alongside the `Font`, same reason as [`resolve_family`]'s: the caller
/// needs it to look up that family's [`crate::fonts::available_weights`]
/// without re-deriving which name actually won.
fn resolve_role_family(name: &str, text: Font, text_name: &str) -> (Font, String) {
    match crate::fonts::family(name) {
        Some(font) => (font, name.to_string()),
        None => (text, text_name.to_string()),
    }
}

/// The font weight applied to sidebar nav-item labels and
/// `primitives::label_text` — a theme-level style choice so every nav/label
/// instance in the app shifts together. `Medium` is the shipped default;
/// `Regular` is the alternative, switchable via the
/// showcase's `--variant N` on the Text page (see
/// `examples/showcase/pages/variant_styles.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelWeight {
    #[default]
    Medium,
    Regular,
}

/// Which material a surface actually renders as. Resolved once per theme
/// (via [`HyprnuxTheme::material_mode`]) rather than per surface, since the
/// reasons it flips are all theme-wide: capability, not per-widget choice.
///
/// **Glass is the primary material** (see `tokens::glass`'s module doc):
/// `Glass` is the mode whenever there's something to blur behind the
/// window. `Opaque` — fixed opaque floors — is the
/// fallback, entered only when glass wouldn't actually show anything (no
/// compositor blur and no shader glass) or accessibility settings ask for
/// solid surfaces outright (`reduce_transparency`, `increase_contrast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialMode {
    /// Every `SurfaceLevel` tint is translucent, at the given
    /// [`GlassIntensity`] — including `Base`, the window slab itself.
    Glass(GlassIntensity),
    /// Every `SurfaceLevel` renders at its AA-verified
    /// `SurfaceLevel::opaque_floor` (see that fn's doc for the exact
    /// values), `increase_contrast` boosting it further. The pre-glass-first
    /// fallback table — never re-tuned to "look like" glass.
    Opaque,
}

/// One text role's look: size, font and ink — what a caller composing its
/// own `text` needs to match a primitive (the setting label and
/// description hierarchy: [`HyprnuxTheme::setting_label`] and
/// [`HyprnuxTheme::setting_description`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRole {
    pub size: f32,
    pub font: Font,
    pub color: Color,
}

/// How a [`heading`](crate::primitives::heading) is drawn: flat
/// text, or with the 1px etch copy under it that read as a faint drop
/// shadow (a "double render") on glass. Still a candidate to compare, so
/// it's set by [`HyprnuxTheme::set_heading_etch`] (the showcase's `--variant
/// etch=0|1|2`), never by the `Appearance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeadingEtch {
    /// The text alone, its canvas one line tall.
    #[default]
    None,
    /// The text over a copy 1px lower (white 12% on dark, black 18% on
    /// light).
    Etched,
    /// [`Self::Etched`] at half strength.
    Subtle,
}

/// Heading hierarchy levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadingLevel {
    /// Page titles — uses `typography.display`
    Display,
    /// Section titles — uses `typography.heading_large`
    Large,
    /// Card/subsection titles — uses `typography.heading_small`
    Small,
}

/// Single source of truth for the Hyprnux visual language.
///
/// Owns all design tokens, produces iced `Theme`, and provides style
/// helpers for primitives and components. Consumers never construct
/// iced themes or pick raw colors — everything flows through this struct.
pub struct HyprnuxTheme {
    has_blur: bool,
    has_glass: bool,
    /// The scheme every token resolves against (`true` = dark). Usually
    /// [`Self::requested_dark`]; an opaque "Solid color" background can
    /// override it ([`hyprnux_appearance::appearance::
    /// solid_color_scheme`]), see [`Self::set_background`].
    dark_mode: bool,
    /// The scheme the caller asked for ([`Self::set_dark`],
    /// or `Appearance::theme` through [`Self::apply_appearance`]).
    requested_dark: bool,
    /// The scheme the desktop's appearance asks for, as last applied by
    /// [`Self::apply_appearance`] — what [`Self::set_window_theme`]'s
    /// override goes back to.
    system_dark: bool,
    /// This window's own light/dark choice over the desktop's, for this
    /// run only — see [`Self::set_window_theme`]. `None`: the desktop's.
    window_dark: Option<bool>,
    typography: Typography,
    spacing: Spacing,
    radii: Radii,
    motion: Motion,
    sizing: Sizing,
    colors: SemanticColors,
    /// Corner-roundness scalar, `0.0..=1.5`. Drives every radius at once via
    /// `radii_for`/`radii()` — `0.0` collapses small/medium/large to true
    /// square, `1.0` is the default scale, `1.5` is the roundest.
    roundness: f32,
    /// Which [`GlassIntensity`] tier `MaterialMode::Glass` resolves to.
    /// Screenshot-tuned starting point (see `tokens::glass`), not derived
    /// from capability — `material_mode()` decides *whether* to use glass
    /// at all; this only decides *how much*, once it does. Defaults to
    /// `GlassIntensity::default()` (`Regular`).
    glass_intensity: GlassIntensity,
    /// Accessibility override (macOS/GNOME "reduce transparency" naming):
    /// forces `material_mode()` to `Opaque` regardless of blur/glass
    /// capability, without touching contrast.
    reduce_transparency: bool,
    /// Accessibility override: forces `material_mode()` to `Opaque` *and*
    /// raises every resolved tier alpha by +0.10 (capped 0.97) on top of
    /// the opaque floor — see `resolve_tier_alpha`.
    increase_contrast: bool,
    /// Accessibility override (`Appearance::reduce_motion`, the desktop's
    /// "Reduce motion" preference — the same axis `hyprnux-shell/services/
    /// Appearance.qml` zeroes its own QML durations/springs/shakes for):
    /// forces [`Self::motion`] to resolve every duration to `0`
    /// ([`Motion::instant`]) instead of the shipped scale
    /// ([`Motion::default_scale`]). See [`Self::reduce_motion`]'s doc for
    /// which primitives read this directly instead (a spinner needs a
    /// static glyph outright, not merely a zero-length spin).
    reduce_motion: bool,
    /// Off by default: see [`Self::set_window_glass_only`].
    window_glass_only: bool,
    /// See [`LabelWeight`]. Defaults to `Medium`.
    label_weight: LabelWeight,
    /// Off by default: see [`Self::set_light_glass_floor`].
    light_glass_floor: Option<f32>,
    /// Set by [`apply_appearance`](Self::apply_appearance) from
    /// `Appearance::background`. `None` (the state `new()` starts in)
    /// keeps `glass_config`'s original per-tier preset selection
    /// (`Thin`/`Base` -> subtle, `Regular` -> standard, `Thick` -> punchy)
    /// for any consumer that hasn't migrated onto the appearance system
    /// yet.
    background_override: Option<BackgroundResolved>,
    /// See [`ChromeConfig`]/[`Self::chrome_config`]. Defaults to `Auto`,
    /// matching `Appearance::default().window_controls`.
    window_controls: ChromeVisibility,
    /// See [`ChromeConfig`]/[`Self::chrome_config`]. Defaults to `false`,
    /// matching `Appearance::default().show_window_title`.
    show_window_title: bool,
    /// Whether the app shows its menus in its own window — see
    /// [`Self::show_app_menus`]. Defaults to `false`, matching
    /// `Appearance::default().show_app_menus`.
    show_app_menus: bool,
    /// See [`ChromeConfig`]/[`Self::chrome_config`]. Defaults to
    /// `ChromeStyle::Handle`, matching
    /// `Appearance::default().window_controls_style`. Set by
    /// [`Self::apply_appearance`]; the showcase's `--chrome-style` QA flag
    /// overrides it on top for A/B screenshotting.
    chrome_style: ChromeStyle,
    /// See [`ChromeConfig`]/[`Self::chrome_config`]. Defaults to
    /// `WindowControlsSide::Center`, matching
    /// `Appearance::default().window_controls_side`; the showcase's
    /// `--chrome-side` QA flag overrides it.
    chrome_side: WindowControlsSide,
    /// The window's live floating/pinned/fullscreen state, as the app last
    /// handed it over — see [`Self::set_window_state`]. `None` until then.
    window_state: Option<ChromeState>,
    /// How the SUPER key shows on a keycap — see [`SuperKeyStyle`].
    /// Defaults to `Hyprnux`, matching `Appearance::default()`; the
    /// showcase's `--super-key` QA flag overrides it.
    super_key_style: SuperKeyStyle,
    /// How a secondary action button is drawn — see
    /// [`Self::set_secondary_button_style`]. Defaults to `Flat`, matching
    /// `Appearance::default()`.
    secondary_button_style: SecondaryButtonStyle,
    /// See [`Self::shell_layout`]. Defaults to `NavStyle::Sidebar`,
    /// matching `Appearance::default().navigation_style`. Set by
    /// [`Self::apply_appearance`]: user-selectable, `Sidebar` by default
    /// (CONTRIBUTING.md, "Layout and shell").
    nav_style: NavStyle,
    /// See [`Self::shell_layout`]. Defaults to `ShellComposition::Flush`,
    /// matching `Appearance::default().shell_composition`. Set by
    /// [`Self::apply_appearance`]: user-selectable, `Flush` by default
    /// (CONTRIBUTING.md, "Layout and shell").
    shell_composition: ShellComposition,
    /// Which light-mode muted-ink tuning `colors()` resolves to — see
    /// [`TextLegibility`]. Defaults to `TextLegibility::Standard`, matching
    /// `Appearance::default().text_legibility` (today's shipped look,
    /// unchanged). Set by [`Self::apply_appearance`]
    /// (`Appearance::text_legibility`); the showcase's `--text-legibility`
    /// QA flag overrides it on top for A/B screenshotting. No-op in dark
    /// mode — see the enum's doc for why only light mode needs it.
    text_legibility: TextLegibility,
    /// The desktop-wide `Appearance::accent_color` override, already
    /// resolved to a [`Color`] — `None` (the state `new()` starts in, and
    /// what an unset/unparsable `accentColor` degrades to) keeps every
    /// accent-based color at its built-in [`SemanticColors`] token, exactly
    /// today's shipped look. Set by [`Self::set_accent`] (called from
    /// [`Self::apply_appearance`]); see [`Self::resolve_colors`] for how it
    /// re-derives `accent`/`accent_strong`/`border_focus`/`chrome_pin`.
    accent_override: Option<Color>,
    /// [`Appearance::color_scheme`]'s `source` — see [`Self::set_color_scheme`]
    /// for exactly what `Wallpaper` changes on top of `accent_override`
    /// above. Defaults to `ColorSchemeSource::Accent`, matching
    /// `Appearance::default().color_scheme.source` (today's shipped look).
    color_scheme_source: ColorSchemeSource,
    /// The last [`Appearance::palette`] handed to [`Self::set_color_scheme`]:
    /// `None` until `hyprnux-palette` has written a
    /// `palette.json` `apply_appearance` could load. Read only when
    /// [`Self::color_scheme_source`] is `Wallpaper` — see
    /// [`Self::resolve_colors`].
    palette: Option<Palette>,
    /// Which [`MenuMaterial`] `primitives::pick_list`'s popover menu and
    /// `components::menu_button`'s panel render at — see that type's doc.
    /// Defaults to `MenuMaterial::Regular`. Not part of the `Appearance`
    /// cascade (undecided, unlike `chrome_style`/`nav_style`/
    /// `shell_composition`) — set directly by [`Self::set_menu_material`],
    /// exercised by the showcase's `--menu-material` QA flag.
    menu_material: MenuMaterial,
    /// **Experimental** — see [`OverlayGlass`]'s doc. Which construction the
    /// menu panel/dialog panel/modal scrim render through. Defaults to
    /// `OverlayGlass::InApp` (today's shipped look, unchanged). Not part of
    /// the `Appearance` cascade, same reason as `menu_material` — set
    /// directly by [`Self::set_overlay_glass`], exercised by the showcase's
    /// `--menu-glass` QA flag.
    overlay_glass: OverlayGlass,
    /// See [`HeadingEtch`] and [`Self::set_heading_etch`].
    heading_etch: HeadingEtch,
    /// The last `FontPrefs` [`Self::set_fonts`] was given — kept so
    /// [`Self::set_title_scaling`] can recompute `typography` on its own,
    /// without needing the whole `Appearance` re-handed to it. Defaults to
    /// `FontPrefs::default()`, matching `typography`'s own
    /// `Typography::default_scale()` starting point.
    font_prefs: FontPrefs,
    /// Which formula `typography.heading_small`/`heading_large`/`display`
    /// were last grown with — see [`TitleScaling`]'s doc. Defaults to
    /// `TitleScaling::default()` (`Additive`). Set via
    /// [`Self::set_title_scaling`]; `apply_appearance` doesn't touch it
    /// (it's a design-system token, not an `Appearance` field — see
    /// `TitleScaling`'s doc), so today only the showcase's future
    /// `--title-scaling` QA flag (H8) overrides it.
    title_scaling: TitleScaling,
    /// The resolved font faces [`Self::set_fonts`] last computed — see
    /// [`FontFamilies`]'s doc. Defaults to `FontFamilies::default()` (every
    /// role at its vendored fallback), matching `font_prefs`' own
    /// `FontPrefs::default()` starting point.
    fonts: FontFamilies,
    /// Which weights each `fonts` role's family actually has a face for —
    /// see [`FontFamilyWeights`]'s doc and [`Self::font_at_weight`]. Defaults
    /// to every role at an empty weight list, which
    /// [`crate::fonts::nearest_weight`] already treats as "unknown, degrade
    /// to request as is" — the same behavior as today, byte-for-byte, until
    /// the first [`Self::set_fonts`] call records real weights.
    font_weights: FontFamilyWeights,
    /// This app's identity for [`Self::glass`]'s per-app look (`glass.apps`) — see
    /// [`Self::set_app_id`]. Defaults to `""`, which never matches a `glass.apps` key, so an
    /// app that never calls `set_app_id` simply draws the `apps` slot's look.
    app_id: String,
    /// See [`Appearance::glass_looks`]. Set by [`Self::apply_appearance`]; defaults to an empty
    /// glass section, every slot on its default look.
    glass_looks: LooksConfig,
    /// [`Self::glass`]'s cache, recomputed (never read stale) by every setter that can change
    /// what it resolves to (`apply_appearance`, `set_dark`, `toggle`, `set_background`,
    /// `set_app_id`, `set_glass_look`, `set_menu_material`), so `glass()` itself is a plain
    /// `HashMap` lookup, cheap enough to call from `view()`. Holds every [`Role`] at both
    /// themes, so a live dark/light toggle never has to recompute anything.
    glass_cache: HashMap<(Role, bool), crate::GlassPreset>,
    /// See [`Appearance::glass_dialog`]. Set by [`Self::apply_appearance`]; `None` leaves the
    /// fixed dialog material as built in.
    glass_dialog: Option<crate::glass::Material>,
    /// [`Self::dialog_glass`] and [`Self::dialog_veil_glass`] at both themes (dark at index 1),
    /// refilled with [`Self::glass`]'s cache by the same setters.
    dialog_glass_cache: [glass::DialogGlass; 2],
}

/// The glass-material family `glass_config` actually builds, once
/// `apply_appearance` has resolved `Appearance::background` — see the
/// `background_override` field doc.
#[derive(Debug, Clone, Copy)]
enum BackgroundResolved {
    Preset(LiquidPresetName),
    /// A "Solid color", resolved by `hyprnux_appearance`'s surface model
    /// (one parse and clamp, shared with third-party themes). Its
    /// `color: None` (absent or unparsable in `appearance.json`) is the
    /// rendered scheme's own glass tint, resolved where it's used
    /// ([`solid_tint`]) so it follows a later scheme change.
    Custom(SolidBackground),
}

/// A "Solid color" background's own tint: its color, or the `dark`
/// scheme's glass tint when it has none — the `Base` tier's tint.
fn solid_tint(solid: &SolidBackground, dark: bool) -> Color {
    crate::appearance::from_rgba(surface::tier_tint(SurfaceTier::Base, dark, Some(solid)))
}

/// How much `text_primary` tints [`HyprnuxTheme::neutral_tile`]'s opaque
/// ground: a tile that reads as a slot, its caption at full contrast.
/// The same value and formula as a badge's neutral pill
/// (`tokens::badge::BADGE_NEUTRAL_TINT`) on purpose, and kept apart on
/// purpose: a tile and a pill are different roles that may diverge, so do
/// not merge the two.
pub const NEUTRAL_TILE_TINT: f32 = 0.14;

impl HyprnuxTheme {
    /// Create a new theme. Dark mode by default.
    pub fn new(has_blur: bool) -> Self {
        let mut theme = Self {
            has_blur,
            has_glass: has_blur,
            dark_mode: true,
            requested_dark: true,
            system_dark: true,
            window_dark: None,
            typography: Typography::default_scale(),
            spacing: Spacing::default_scale(),
            radii: Radii::default_scale(),
            motion: Motion::default_scale(),
            sizing: Sizing::default_scale(),
            colors: crate::tokens::colors::dark(),
            roundness: 1.0,
            glass_intensity: GlassIntensity::default(),
            reduce_transparency: false,
            increase_contrast: false,
            reduce_motion: false,
            window_glass_only: false,
            label_weight: LabelWeight::default(),
            light_glass_floor: None,
            background_override: None,
            window_controls: ChromeVisibility::default(),
            show_window_title: false,
            show_app_menus: false,
            chrome_style: ChromeStyle::default(),
            chrome_side: WindowControlsSide::default(),
            window_state: None,
            super_key_style: SuperKeyStyle::default(),
            secondary_button_style: SecondaryButtonStyle::default(),
            nav_style: NavStyle::default(),
            shell_composition: ShellComposition::default(),
            text_legibility: TextLegibility::default(),
            accent_override: None,
            color_scheme_source: ColorSchemeSource::default(),
            palette: None,
            menu_material: MenuMaterial::default(),
            overlay_glass: OverlayGlass::default(),
            heading_etch: HeadingEtch::default(),
            font_prefs: FontPrefs::default(),
            title_scaling: TitleScaling::default(),
            fonts: FontFamilies::default(),
            font_weights: FontFamilyWeights::default(),
            app_id: String::new(),
            glass_looks: LooksConfig::default(),
            glass_cache: HashMap::new(),
            glass_dialog: None,
            dialog_glass_cache: Default::default(),
        };
        theme.recompute_glass_cache();
        theme
    }
}
