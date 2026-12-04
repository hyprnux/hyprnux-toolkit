//! The full semantic color palette (dark/light-mode adaptive) and its pure
//! resolution — the counterpart of `hyprnux-ui`'s `tokens::colors`/`theme::
//! HyprnuxTheme::resolve_colors`, so a non-`iced` tool can compute exactly
//! the same colors every `hyprnux-ui` app renders.
//!
//! [`SemanticColors`] is generic over its color type (`SemanticColors<C =
//! Rgba>`), the same pattern [`crate::appearance::palette::Palette`] uses:
//! [`SemanticColors::dark`]/[`SemanticColors::light_tuned`]/[`SemanticColors::
//! resolve_for`] are only ever defined for the concrete `Rgba` (they
//! construct literal colors and run [`super::accent`]'s math, which this
//! crate can only do in its own `Rgba` — see this module's doc on why a
//! fully-generic-over-`C` constructor isn't possible across the crate
//! boundary), while [`SemanticColors::resolve`] (a plain field lookup) and
//! [`SemanticColors::map`] (the `Rgba -> C` conversion) work for any `C`.
//! `hyprnux-ui` aliases its own `tokens::colors::SemanticColors` to
//! `SemanticColors<iced::Color>` and calls [`SemanticColors::map`] with its
//! own `Rgba -> iced::Color` conversion wherever this crate would otherwise
//! need to know about `iced::Color` — which it never does (see this crate's
//! own `Cargo.toml` doc: no `iced`, ever).

use super::accent;
use super::Rgba;
use crate::appearance::palette::Palette;
use crate::appearance::{AppearanceModel, ColorSchemeSource, TextLegibility};
use crate::surface::{tier_tint, SurfaceTier};

/// Semantic color for status-driven UI elements (badges, colored_text, alerts).
/// Consumers use this enum instead of raw color values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticColor {
    Success,
    Warning,
    Danger,
    Info,
    Accent,
}

/// Full semantic color palette — adapts to dark/light mode. Never
/// constructed directly by a `hyprnux-ui` consumer; accessed via
/// `HyprnuxTheme::colors()`. Generic over its color type — see this
/// module's own doc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticColors<C = Rgba> {
    // Text hierarchy
    pub text_primary: C,
    pub text_secondary: C,
    /// A third, still-AA-large (>=3:1) text step for metadata/timestamps on
    /// Regular/Thick/Base surfaces. Never used on `Thin` — see `hyprnux-ui`'s
    /// `contrast.rs`.
    pub text_tertiary: C,
    pub text_disabled: C,
    pub text_on_accent: C,
    pub text_mono: C,

    // Accent / status
    pub accent: C,
    /// `accent`, darkened just enough for `text_on_accent` on it to reach
    /// WCAG 4.7:1 (the margin an 8-bit color and antialiased glyph edges
    /// eat against a bare 4.5) — the fill *behind* a label (primary
    /// button, selected segment, any other accent surface carrying
    /// `text_on_accent`). Equal to `accent` whenever `accent` already
    /// clears it — true of both shipped token defaults below. Non-text
    /// accents (switches, slider/progress fills, checkboxes/radios, the
    /// focus ring, indicators, `chrome_pin`, the 30%-alpha selection
    /// highlight) use plain `accent` instead — 3:1 is enough for those.
    /// See [`Self::resolve_for`]/[`accent::with_contrast`].
    pub accent_strong: C,
    /// A tonal "container" surface tinted by `accent` — the same
    /// treatment `hyprnux-ui`'s `components::layout::nav_button_style`'s
    /// selected-pill fill hand-rolls (`accent` at 18% alpha), as a
    /// first-class token so it isn't a private literal there.
    /// With a Material You palette loaded (`Appearance::color_scheme.source
    /// == ColorSchemeSource::Wallpaper`), this becomes that
    /// palette's own `primaryContainer` role for the current mode instead —
    /// see [`Self::resolve_for`]. **Not yet wired into `nav_button_style`
    /// itself**: swapping an existing call site onto it is a visual change
    /// that needs its own A/B validation.
    pub accent_container: C,
    /// `accent` darkened only as far as needed for a white (`text_on_accent`)
    /// glyph or knob on it to reach 3:1, the WCAG 1.4.11 non-text threshold:
    /// the fill of a checked checkbox and of a toggle's on track. The
    /// shipped default accent already clears it, so this equals `accent`
    /// there; it only diverges for a pale accent, typically a Material You
    /// `primary` in dark mode (a pastel). Text on an accent fill uses
    /// `accent_strong` (4.7:1) instead. The shell mirrors this as
    /// `accentGlyphFill`.
    pub accent_glyph_fill: C,
    /// `accent` as a **graphic** (WCAG 1.4.11, 3:1) on the opaque Base
    /// surface: `accent` itself when it already reaches 3:1 against it,
    /// else lightened (dark mode) or darkened (light mode), hue kept, just
    /// far enough to reach 3.2:1 — a drawing (the arcs of a stage ring,
    /// the ridges of a fingerprint) that must read on a card. Equal to
    /// `accent` in light mode for the shipped default; in dark mode the
    /// shipped `accent` is a deep blue that misses 3:1 (2.8:1) and this
    /// is a lighter one. Not `accent_strong`: that one is derived for white
    /// `text_on_accent`, so it only ever darkens (away from a dark surface)
    /// and is the shipped `accent` in dark mode. Text and fills carrying
    /// text keep `accent_strong`; switches and sliders keep `accent`. See
    /// [`Self::resolve_for`]/[`accent::for_graphic`].
    pub accent_graphic: C,
    pub success: C,
    /// `success` as a graphic: the `accent_graphic` rule, for a drawing in
    /// the success tone. Equal to `success` wherever it already reaches
    /// 3:1 on the opaque Base surface (dark mode); in light mode the
    /// shipped green (2.97:1, a hair under) darkens a little. 3:1, for a
    /// drawing, never for text: the suffix is not `accent_strong`'s 4.7:1.
    pub success_strong: C,
    pub warning: C,
    /// `warning` as a graphic: the `accent_graphic` rule, for a drawing in
    /// the warning tone. Equal to `warning` in dark mode; in light mode
    /// the shipped amber (2.2:1) darkens to a deeper amber. 3:1, for a
    /// drawing, never for text: the suffix is not `accent_strong`'s 4.7:1.
    pub warning_strong: C,
    pub danger: C,
    /// `danger` as a graphic: the `accent_graphic` rule, for a drawing in
    /// the danger tone. Equal to `danger` in both shipped modes, which
    /// already clear 3:1, and diverging only if a tone is retuned. 3:1,
    /// for a drawing, never for text: the suffix is not `accent_strong`'s
    /// 4.7:1.
    pub danger_strong: C,
    pub info: C,

    // Surfaces
    pub surface_overlay: C,
    pub border_subtle: C,
    pub border_emphasis: C,
    pub border_focus: C,

    /// Top-edge highlight for `Elevation::Raised` surfaces (white 10%, both
    /// modes — it reads as a light catch, not a themed tint).
    pub highlight_top: C,
    /// Backdrop behind `Elevation::Overlay` (dialogs/sheets).
    pub scrim: C,

    // Interactive states
    pub hover_overlay: C,
    pub pressed_overlay: C,
    /// Off-track fill for `hyprnux-ui`'s `primitives::switch`/`toggle`. Dark
    /// mode: 24 % white, lifted from `hover_overlay`'s 6 % so an off switch
    /// reads on a sheet. Light mode: an opaque, Apple-style mid-grey, not
    /// `hover_overlay`'s near-white translucent fill — an accepted contrast
    /// trade-off.
    pub toggle_track_off: C,

    // Window chrome cluster — `hyprnux-ui`'s `components::window_chrome`.
    // Fixed hues, mode-independent (macOS-style traffic lights read the
    // same in dark and light chrome), except `chrome_pin` which follows
    // `accent`.
    /// Close button (`#FF5F57`).
    pub chrome_close: C,
    /// Float/Tile button (`#FEBC2E`).
    pub chrome_float: C,
    /// Pin button — mirrors `accent`.
    pub chrome_pin: C,
    /// Fullscreen button (`#28C840`).
    pub chrome_fullscreen: C,
    /// Idle-state chrome circle fill — monochrome, not one of the four
    /// semantic hues: white 22% alpha in dark mode, black 16% alpha in
    /// light mode. Every circle renders this until the pointer enters the
    /// cluster, at which point it switches to its own semantic color.
    pub chrome_idle: C,
}

impl<C: Copy> SemanticColors<C> {
    /// Resolve a [`SemanticColor`] enum to its concrete color value.
    pub fn resolve(&self, semantic: SemanticColor) -> C {
        match semantic {
            SemanticColor::Success => self.success,
            SemanticColor::Warning => self.warning,
            SemanticColor::Danger => self.danger,
            SemanticColor::Info => self.info,
            SemanticColor::Accent => self.accent,
        }
    }

    /// Converts every field through `f`, the bridge from this crate's own
    /// `Rgba` to a consumer's own color type (`hyprnux-ui`'s `iced::Color`)
    /// — see this module's own doc for why `dark`/`light_tuned`/
    /// `resolve_for` can't just be generic over `C` themselves.
    pub fn map<D>(&self, f: impl Fn(C) -> D) -> SemanticColors<D> {
        SemanticColors {
            text_primary: f(self.text_primary),
            text_secondary: f(self.text_secondary),
            text_tertiary: f(self.text_tertiary),
            text_disabled: f(self.text_disabled),
            text_on_accent: f(self.text_on_accent),
            text_mono: f(self.text_mono),
            accent: f(self.accent),
            accent_strong: f(self.accent_strong),
            accent_container: f(self.accent_container),
            accent_glyph_fill: f(self.accent_glyph_fill),
            accent_graphic: f(self.accent_graphic),
            success: f(self.success),
            success_strong: f(self.success_strong),
            warning: f(self.warning),
            warning_strong: f(self.warning_strong),
            danger: f(self.danger),
            danger_strong: f(self.danger_strong),
            info: f(self.info),
            surface_overlay: f(self.surface_overlay),
            border_subtle: f(self.border_subtle),
            border_emphasis: f(self.border_emphasis),
            border_focus: f(self.border_focus),
            highlight_top: f(self.highlight_top),
            scrim: f(self.scrim),
            hover_overlay: f(self.hover_overlay),
            pressed_overlay: f(self.pressed_overlay),
            toggle_track_off: f(self.toggle_track_off),
            chrome_close: f(self.chrome_close),
            chrome_float: f(self.chrome_float),
            chrome_pin: f(self.chrome_pin),
            chrome_fullscreen: f(self.chrome_fullscreen),
            chrome_idle: f(self.chrome_idle),
        }
    }
}

/// The ground a graphic tone is measured on: the opaque Base surface (the
/// scheme's glass tint at alpha 1, no compositor glass behind it), as
/// `hyprnux-ui`'s `HyprnuxTheme::accent_text` takes it. A glass surface over a
/// bright or dark backdrop, and a "Solid color" background, are not covered.
fn graphic_ground(dark: bool) -> Rgba {
    Rgba {
        a: 1.0,
        ..tier_tint(SurfaceTier::Base, dark, None)
    }
}

impl SemanticColors<Rgba> {
    pub fn dark() -> Self {
        let text_on_accent = Rgba::from_rgb(1.0, 1.0, 1.0);
        // Accent: cool blue, darkened from an earlier, brighter value —
        // white `text_on_accent` needs a backdrop luminance low enough
        // to clear 4.5:1, which the original (0.30, 0.56, 0.92) missed
        // (measured ~3.27:1). See `hyprnux-ui`'s `contrast::audit_theme`
        // tests.
        let accent = Rgba::from_rgb(0.12, 0.34, 0.78);
        let ground = graphic_ground(true);
        let success = Rgba::from_rgb(0.30, 0.78, 0.48);
        let warning = Rgba::from_rgb(0.92, 0.72, 0.20);
        let danger = Rgba::from_rgb(0.92, 0.32, 0.32);
        Self {
            // Text — light on dark
            text_primary: Rgba::from_rgb(0.96, 0.96, 0.98),
            text_secondary: Rgba::from_rgb(0.82, 0.82, 0.87),
            // Brighter than a plain "third step" would suggest — tuned by
            // the contrast audit so it still clears AA-large even against a
            // worst-case white backdrop showing through a maximally-vibrant
            // Thin surface (see `hyprnux-ui`'s `contrast::audit_theme` tests).
            text_tertiary: Rgba::from_rgb(0.74, 0.74, 0.78),
            text_disabled: Rgba::from_rgb(0.52, 0.52, 0.58),
            text_on_accent,
            text_mono: Rgba::from_rgb(0.82, 0.88, 0.94),

            accent,
            // Already clears 4.7:1 against `text_on_accent` (see this
            // module's tests) — identical to `accent` for the shipped
            // default, diverging only once [`Self::resolve_for`] overrides
            // `accent` with a user-picked color.
            accent_strong: accent::with_contrast(accent, text_on_accent, 4.7),
            // 18% literal alpha — matches `nav_button_style`'s own literal
            // until a palette overrides it (see this field's own doc).
            accent_container: Rgba { a: 0.18, ..accent },
            accent_glyph_fill: accent::with_contrast(accent, text_on_accent, 3.0),
            // Lighter than `accent`, which misses 3:1 on the dark surface
            // (2.8:1); the three status tones below already clear it, so
            // their `_strong` is the tone itself here.
            accent_graphic: accent::for_graphic(accent, ground),
            success,
            success_strong: accent::for_graphic(success, ground),
            warning,
            warning_strong: accent::for_graphic(warning, ground),
            danger,
            danger_strong: accent::for_graphic(danger, ground),
            info: Rgba::from_rgb(0.40, 0.68, 0.92),

            // Surfaces
            surface_overlay: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.50,
            },
            border_subtle: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.12,
            },
            border_emphasis: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.24,
            },
            border_focus: Rgba {
                r: 0.30,
                g: 0.56,
                b: 0.92,
                a: 0.80,
            },
            highlight_top: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            },
            scrim: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.55,
            },

            // Interactive
            hover_overlay: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.06,
            },
            pressed_overlay: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            },
            // 24 % white, see this field's own doc.
            toggle_track_off: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.24,
            },

            // Window chrome
            chrome_close: Rgba {
                r: 1.0,
                g: 0.373,
                b: 0.341,
                a: 1.0,
            },
            chrome_float: Rgba {
                r: 0.996,
                g: 0.737,
                b: 0.180,
                a: 1.0,
            },
            // Mirrors `accent` — see this field's own doc.
            chrome_pin: accent,
            chrome_fullscreen: Rgba {
                r: 0.157,
                g: 0.784,
                b: 0.251,
                a: 1.0,
            },
            chrome_idle: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.22,
            },
        }
    }

    /// Light-mode palette, parameterized by [`TextLegibility`] — see that
    /// enum's doc for what each variant changes and why. Only the muted-ink
    /// trio (`text_secondary`/`text_tertiary`/`text_disabled`) varies;
    /// every other field is identical across all three variants.
    /// `TextLegibility::Standard` is the baseline light palette.
    pub fn light_tuned(legibility: TextLegibility) -> Self {
        let (text_secondary, text_tertiary, text_disabled) = if legibility.darkens_text() {
            (
                Rgba::from_rgb(0.09, 0.09, 0.13),
                Rgba::from_rgb(0.16, 0.16, 0.19),
                Rgba::from_rgb(0.40, 0.40, 0.44),
            )
        } else {
            (
                Rgba::from_rgb(0.24, 0.24, 0.30),
                // Darker than a plain "third step" would suggest — tuned by
                // the contrast audit so it still clears AA (4.5:1) on
                // `Regular`/`Thick` even against a worst-case black backdrop
                // showing through those near-opaque tiers.
                Rgba::from_rgb(0.34, 0.34, 0.36),
                Rgba::from_rgb(0.50, 0.50, 0.55),
            )
        };
        let text_on_accent = Rgba::from_rgb(1.0, 1.0, 1.0);
        // Accent: cool blue (slightly darker for contrast on light)
        let accent = Rgba::from_rgb(0.20, 0.44, 0.82);
        let ground = graphic_ground(false);
        let success = Rgba::from_rgb(0.18, 0.62, 0.36);
        let warning = Rgba::from_rgb(0.82, 0.60, 0.08);
        let danger = Rgba::from_rgb(0.82, 0.22, 0.22);
        Self {
            // Text — dark on light
            text_primary: Rgba::from_rgb(0.06, 0.06, 0.09),
            text_secondary,
            text_tertiary,
            text_disabled,
            text_on_accent,
            text_mono: Rgba::from_rgb(0.12, 0.22, 0.38),

            accent,
            // Already clears 4.7:1 against `text_on_accent` (see this
            // module's tests) — identical to `accent` for the shipped
            // default; see `dark()`'s matching comment.
            accent_strong: accent::with_contrast(accent, text_on_accent, 4.7),
            // 18% literal alpha — matches `nav_button_style`'s own literal
            // until a palette overrides it (see this field's own doc).
            accent_container: Rgba { a: 0.18, ..accent },
            accent_glyph_fill: accent::with_contrast(accent, text_on_accent, 3.0),
            // `accent` already clears 3:1 on the light surface; `success`
            // and `warning` do not (2.97 and 2.21:1), so theirs darken.
            accent_graphic: accent::for_graphic(accent, ground),
            success,
            success_strong: accent::for_graphic(success, ground),
            warning,
            warning_strong: accent::for_graphic(warning, ground),
            danger,
            danger_strong: accent::for_graphic(danger, ground),
            info: Rgba::from_rgb(0.22, 0.52, 0.82),

            // Surfaces
            surface_overlay: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.30,
            },
            border_subtle: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.08,
            },
            border_emphasis: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.18,
            },
            border_focus: Rgba {
                r: 0.20,
                g: 0.44,
                b: 0.82,
                a: 0.80,
            },
            highlight_top: Rgba {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.10,
            },
            scrim: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.35,
            },

            // Interactive
            hover_overlay: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.04,
            },
            pressed_overlay: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.08,
            },
            // Opaque Apple-style mid-grey — see this
            // field's own doc for the accepted contrast trade-off.
            toggle_track_off: Rgba {
                r: 0.44,
                g: 0.44,
                b: 0.46,
                a: 1.0,
            },

            // Window chrome
            chrome_close: Rgba {
                r: 1.0,
                g: 0.373,
                b: 0.341,
                a: 1.0,
            },
            chrome_float: Rgba {
                r: 0.996,
                g: 0.737,
                b: 0.180,
                a: 1.0,
            },
            // Mirrors `accent` — see this field's own doc.
            chrome_pin: accent,
            chrome_fullscreen: Rgba {
                r: 0.157,
                g: 0.784,
                b: 0.251,
                a: 1.0,
            },
            chrome_idle: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.16,
            },
        }
    }

    /// The pure form of `hyprnux-ui`'s `theme::HyprnuxTheme::
    /// resolve_colors` — the single function that decides every desktop
    /// app's `accent`/`accent_strong`/`accent_container`/
    /// `accent_glyph_fill`/`border_focus`/`chrome_pin`, given the same
    /// inputs `HyprnuxTheme` tracks. This is the function
    /// `hyprnux-desktop-sync` (and later a portal daemon) should call to
    /// reproduce the exact same colors it writes into a KDE color scheme or
    /// GTK CSS file — see [`ResolveInputs`] for the exact inputs it needs.
    ///
    /// With `inputs.accent_override` still `None` and `inputs.palette`
    /// `None` (or `inputs.color_scheme_source` not [`ColorSchemeSource::
    /// Wallpaper`]) this returns [`Self::dark`]/[`Self::light_tuned`]
    /// completely unchanged — the built-in look. Once an override or a
    /// wallpaper palette applies, the following fields re-derive, matching
    /// `hyprnux-shell/services/Appearance.qml`'s own `accent`/`accentStrong`
    /// properties bit-for-bit (see [`super::accent`]):
    ///
    /// - `accent`: the raw override color in dark mode, darkened by `0.15`
    ///   ([`accent::darken`]) in light mode.
    /// - `accent_strong`: `accent` darkened just enough for `text_on_accent`
    ///   on it to reach `4.7:1` ([`accent::with_contrast`]) — the fill
    ///   behind a label (primary buttons, selected segments).
    /// - `border_focus`: `accent`'s RGB at the token's own alpha (`0.80` in
    ///   both palettes) — the focus ring is a non-text accent use, so it
    ///   never needs `accent_strong`.
    /// - `chrome_pin`: always just `colors.accent`, override or not.
    /// - `accent_graphic`: `accent` as a drawing on the opaque Base surface,
    ///   lightened or darkened only if it misses `3:1`
    ///   ([`accent::for_graphic`]). The `success_strong`/`warning_strong`/
    ///   `danger_strong` tones derive the same way from their fixed tones,
    ///   so they never depend on these inputs beyond the mode.
    ///
    /// **Wallpaper palette**: when `inputs.color_scheme_source` is
    /// [`ColorSchemeSource::Wallpaper`] *and* `inputs.palette` is `Some`,
    /// this entirely replaces the override path above for `accent`/
    /// `accent_strong`/`border_focus` (an `accentColor` override set at the
    /// same time is simply not read — `colorScheme.source` decides which
    /// one wins, matching `docs/appearance-schema.md`'s "wallpaper ignores
    /// accentColor" framing):
    ///
    /// - `accent`: one Hyprnux identity in both modes, a vivid accent with
    ///   white text on it (same rule as the shell's
    ///   `PaletteLogic.pickAccent`). Light mode: `palette.light.primary`,
    ///   **not** darkened by `0.15` the way a raw hex override is (M3
    ///   already tunes it for light mode). Dark mode: `palette.dark`'s
    ///   pastel `primary` mixed toward that vivid `light.primary` until
    ///   `text_on_accent` reaches `4.7:1` ([`accent::with_contrast_toward`]),
    ///   rather than darkened toward black, which looked grayish.
    /// - `accent_strong`/`border_focus`: re-derived from that `accent`,
    ///   exactly the same two formulas as the override branch.
    /// - `accent_container`: that scheme's `primary_container`, verbatim —
    ///   M3 already pairs it with `primary` at the right tone.
    ///
    /// Without a loaded palette (`source == Accent`, or `Wallpaper` with no
    /// palette loaded yet), `accent_container` instead derives from
    /// whatever `accent` the block above resolved to: that color at 18%
    /// alpha, the same literal `hyprnux-ui`'s `components::layout::
    /// nav_button_style`'s selected-pill fill hand-rolls.
    pub fn resolve_for(inputs: ResolveInputs<'_>) -> Self {
        let mut colors = if inputs.dark_mode {
            Self::dark()
        } else {
            Self::light_tuned(inputs.text_legibility)
        };
        if let Some(raw) = inputs.accent_override {
            let accent_color = if inputs.dark_mode {
                raw
            } else {
                accent::darken(raw, 0.15)
            };
            colors.accent_strong = accent::with_contrast(accent_color, colors.text_on_accent, 4.7);
            colors.border_focus = Rgba {
                a: colors.border_focus.a,
                ..accent_color
            };
            colors.accent = accent_color;
        }
        colors.accent_container = match (inputs.color_scheme_source, inputs.palette) {
            (ColorSchemeSource::Wallpaper, Some(palette)) => {
                let (roles, accent_color) = if inputs.dark_mode {
                    let vivid = accent::with_contrast_toward(
                        palette.dark.primary,
                        palette.light.primary,
                        colors.text_on_accent,
                        4.7,
                    );
                    (&palette.dark, vivid)
                } else {
                    (&palette.light, palette.light.primary)
                };
                colors.accent_strong =
                    accent::with_contrast(accent_color, colors.text_on_accent, 4.7);
                colors.border_focus = Rgba {
                    a: colors.border_focus.a,
                    ..accent_color
                };
                colors.accent = accent_color;
                roles.primary_container
            }
            _ => Rgba {
                a: 0.18,
                ..colors.accent
            },
        };
        colors.chrome_pin = colors.accent;
        colors.accent_glyph_fill = accent::with_contrast(colors.accent, colors.text_on_accent, 3.0);
        colors.accent_graphic =
            accent::for_graphic(colors.accent, graphic_ground(inputs.dark_mode));
        colors
    }
}

impl SemanticColors<Rgba> {
    /// [`resolve_for`](Self::resolve_for) with the inputs an appearance
    /// gives: the one place a process that reads `appearance.json`
    /// itself (the portal, `hyprnux-desktop-sync`) turns it into colors, so
    /// they can't drift from each other. `hyprnux-ui` keeps each input as
    /// theme state (its QA flags override them one by one) and calls
    /// `resolve_for` directly.
    pub fn for_appearance<P>(
        appearance: &AppearanceModel<P>,
        dark_mode: bool,
        palette: Option<&Palette<Rgba>>,
    ) -> Self {
        Self::resolve_for(ResolveInputs::from_appearance(
            appearance, dark_mode, palette,
        ))
    }
}

impl<'a> ResolveInputs<'a> {
    /// The inputs `appearance` gives in `dark_mode`, with `palette` (read
    /// only when its color scheme follows the wallpaper). An `accentColor`
    /// that isn't `#rrggbb` counts as no override, as everywhere.
    pub fn from_appearance<P>(
        appearance: &AppearanceModel<P>,
        dark_mode: bool,
        palette: Option<&'a Palette<Rgba>>,
    ) -> Self {
        Self {
            dark_mode,
            text_legibility: appearance.text_legibility,
            accent_override: appearance.accent_color.as_deref().and_then(Rgba::parse_hex),
            color_scheme_source: appearance.color_scheme.source,
            palette,
        }
    }
}

/// Inputs to [`SemanticColors::resolve_for`] — everything `hyprnux-ui`'s
/// `HyprnuxTheme` tracks that the resolution reads. Borrows `palette`
/// rather than owning it since a caller (`HyprnuxTheme::resolve_colors`)
/// typically already holds it and only needs it for the duration of one
/// call.
pub struct ResolveInputs<'a> {
    pub dark_mode: bool,
    pub text_legibility: TextLegibility,
    /// The desktop-wide `Appearance::accent_color` override, already parsed
    /// — `None` keeps every accent-based color at its built-in token value.
    pub accent_override: Option<Rgba>,
    /// [`crate::appearance::ColorSchemeConfig::source`] — which accent
    /// source to read; see [`SemanticColors::resolve_for`]'s doc.
    pub color_scheme_source: ColorSchemeSource,
    /// The last loaded Material You palette, if any — read
    /// only when `color_scheme_source` is [`ColorSchemeSource::Wallpaper`].
    pub palette: Option<&'a Palette<Rgba>>,
}

#[cfg(test)]
mod text_legibility_tests {
    use super::*;

    #[test]
    fn for_appearance_reads_the_accent_legibility_and_source() {
        let mut appearance = crate::appearance::Appearance {
            accent_color: Some("#E0457B".to_string()),
            text_legibility: TextLegibility::Enhanced,
            ..Default::default()
        };
        let expected = SemanticColors::resolve_for(ResolveInputs {
            dark_mode: false,
            text_legibility: TextLegibility::Enhanced,
            accent_override: Rgba::parse_hex("#E0457B"),
            color_scheme_source: ColorSchemeSource::Accent,
            palette: None,
        });
        assert_eq!(
            SemanticColors::for_appearance(&appearance, false, None),
            expected
        );

        // Not `#rrggbb`: no override, the built-in accent.
        appearance.accent_color = Some("pink".to_string());
        assert_eq!(
            SemanticColors::for_appearance(&appearance, true, None).accent,
            SemanticColors::dark().accent
        );
    }

    #[test]
    fn standard_matches_the_original_shipped_values() {
        // Locks in `Standard`'s exact baseline literals — a regression here
        // means `Standard` silently changed the baseline look.
        let standard = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(standard.text_secondary, Rgba::from_rgb(0.24, 0.24, 0.30));
        assert_eq!(standard.text_tertiary, Rgba::from_rgb(0.34, 0.34, 0.36));
        assert_eq!(standard.text_disabled, Rgba::from_rgb(0.50, 0.50, 0.55));
    }

    #[test]
    fn enhanced_and_maximum_darken_the_muted_ink_scale() {
        let standard = SemanticColors::light_tuned(TextLegibility::Standard);
        for legibility in [TextLegibility::Enhanced, TextLegibility::Maximum] {
            let tuned = SemanticColors::light_tuned(legibility);
            assert!(
                tuned.text_secondary.relative_luminance()
                    < standard.text_secondary.relative_luminance()
            );
            assert!(
                tuned.text_tertiary.relative_luminance()
                    < standard.text_tertiary.relative_luminance()
            );
            assert!(
                tuned.text_disabled.relative_luminance()
                    < standard.text_disabled.relative_luminance()
            );
        }
    }

    #[test]
    fn enhanced_and_maximum_share_the_same_darkened_scale() {
        let enhanced = SemanticColors::light_tuned(TextLegibility::Enhanced);
        let maximum = SemanticColors::light_tuned(TextLegibility::Maximum);
        assert_eq!(enhanced.text_secondary, maximum.text_secondary);
        assert_eq!(enhanced.text_tertiary, maximum.text_tertiary);
        assert_eq!(enhanced.text_disabled, maximum.text_disabled);
    }

    #[test]
    fn only_maximum_backplates_recessed_text() {
        assert!(!TextLegibility::Standard.backplates_recessed_text());
        assert!(!TextLegibility::Enhanced.backplates_recessed_text());
        assert!(TextLegibility::Maximum.backplates_recessed_text());
    }

    #[test]
    fn only_standard_skips_darkening() {
        assert!(!TextLegibility::Standard.darkens_text());
        assert!(TextLegibility::Enhanced.darkens_text());
        assert!(TextLegibility::Maximum.darkens_text());
    }
}

#[cfg(test)]
mod toggle_track_off_tests {
    use super::*;

    /// Dark mode's off-track is a translucent 24 % white: above
    /// `hover_overlay`'s 6 %, so an off switch doesn't vanish into a row.
    #[test]
    fn dark_is_a_lifted_translucent_white() {
        let dark = SemanticColors::dark();
        assert_eq!(dark.toggle_track_off.a, 0.24);
        assert!(dark.toggle_track_off.a > dark.hover_overlay.a);
    }

    /// Light mode's off-track is opaque (alpha 1.0) and distinct from
    /// `hover_overlay` — the near-white translucent fill this replaces.
    #[test]
    fn light_is_opaque_and_distinct_from_hover_overlay() {
        let light = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(light.toggle_track_off.a, 1.0);
        assert_ne!(light.toggle_track_off, light.hover_overlay);
    }

    /// Same value across every `TextLegibility` variant — this token isn't
    /// part of the muted-ink scale that fn parameterizes.
    #[test]
    fn light_is_the_same_across_text_legibility_variants() {
        let standard = SemanticColors::light_tuned(TextLegibility::Standard);
        for legibility in [TextLegibility::Enhanced, TextLegibility::Maximum] {
            let tuned = SemanticColors::light_tuned(legibility);
            assert_eq!(tuned.toggle_track_off, standard.toggle_track_off);
        }
    }
}

#[cfg(test)]
mod accent_tests {
    use super::*;

    /// `chrome_pin` always mirrors `accent` — see that field's doc — for
    /// both shipped palettes, not just re-derived once
    /// [`SemanticColors::resolve_for`] runs.
    #[test]
    fn chrome_pin_mirrors_accent() {
        let dark = SemanticColors::dark();
        assert_eq!(dark.chrome_pin, dark.accent);
        let light = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(light.chrome_pin, light.accent);
    }

    /// Both shipped token defaults already clear `accentStrong`'s `4.7:1`
    /// target against `text_on_accent`, so `accent_strong == accent` with no
    /// override, so the shipped look is unchanged (see
    /// [`SemanticColors::resolve_for`]'s doc).
    #[test]
    fn accent_strong_matches_accent_for_shipped_defaults() {
        let dark = SemanticColors::dark();
        assert_eq!(dark.accent_strong, dark.accent);
        let light = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(light.accent_strong, light.accent);
    }

    /// `accent_container` is `accent` at 18% alpha, matching `hyprnux-ui`'s
    /// `components::layout::nav_button_style`'s own literal, for both
    /// shipped palettes.
    #[test]
    fn accent_container_is_accent_at_18_percent_alpha() {
        let dark = SemanticColors::dark();
        assert_eq!(
            dark.accent_container,
            Rgba {
                a: 0.18,
                ..dark.accent
            }
        );
        let light = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(
            light.accent_container,
            Rgba {
                a: 0.18,
                ..light.accent
            }
        );
    }
}

#[cfg(test)]
mod graphic_tone_tests {
    use super::*;

    fn graphics(colors: &SemanticColors) -> [(&'static str, Rgba, Rgba); 4] {
        [
            ("accent", colors.accent, colors.accent_graphic),
            ("success", colors.success, colors.success_strong),
            ("warning", colors.warning, colors.warning_strong),
            ("danger", colors.danger, colors.danger_strong),
        ]
    }

    /// The shipped tones: a tone that clears 3:1 on the opaque Base
    /// surface is its own graphic, one that misses moves away from the
    /// surface (darker in light mode, lighter in dark mode) to 3.2:1.
    #[test]
    fn shipped_tones_keep_or_move_away_from_the_surface() {
        for dark in [true, false] {
            let colors = if dark {
                SemanticColors::dark()
            } else {
                SemanticColors::light_tuned(TextLegibility::Standard)
            };
            let ground = graphic_ground(dark);
            for (name, tone, graphic) in graphics(&colors) {
                if tone.contrast_ratio(&ground) >= accent::GRAPHIC_MIN {
                    assert_eq!(graphic, tone, "{name} dark={dark}");
                } else {
                    assert_ne!(graphic, tone, "{name} dark={dark}");
                    let lighter = graphic.relative_luminance() > tone.relative_luminance();
                    assert_eq!(lighter, dark, "{name} dark={dark}");
                }
            }
        }
    }

    /// The three shipped cases the drawings were retuned for: light
    /// `warning`/`success` and dark `accent` miss 3:1, the rest do not.
    #[test]
    fn only_light_warning_success_and_dark_accent_diverge() {
        let light = SemanticColors::light_tuned(TextLegibility::Standard);
        assert_eq!(light.accent_graphic, light.accent);
        assert_eq!(light.danger_strong, light.danger);
        assert_ne!(light.warning_strong, light.warning);
        assert_ne!(light.success_strong, light.success);

        let dark = SemanticColors::dark();
        assert_ne!(dark.accent_graphic, dark.accent);
        assert_eq!(dark.success_strong, dark.success);
        assert_eq!(dark.warning_strong, dark.warning);
        assert_eq!(dark.danger_strong, dark.danger);
    }

    /// Every graphic tone reaches 3:1 on the opaque Base surface for every
    /// mode, legibility and accent source `resolve_for` takes.
    #[test]
    fn every_graphic_tone_reaches_3_to_1_for_every_input() {
        let overrides = [
            None,
            Rgba::parse_hex("#4D8FEB"),
            Rgba::parse_hex("#FFEE33"),
            Rgba::parse_hex("#A6C8FF"),
            Rgba::parse_hex("#000000"),
            Rgba::parse_hex("#FFFFFF"),
        ];
        for dark_mode in [true, false] {
            let ground = graphic_ground(dark_mode);
            for text_legibility in [
                TextLegibility::Standard,
                TextLegibility::Enhanced,
                TextLegibility::Maximum,
            ] {
                for accent_override in overrides {
                    let colors = SemanticColors::resolve_for(ResolveInputs {
                        dark_mode,
                        text_legibility,
                        accent_override,
                        color_scheme_source: ColorSchemeSource::Accent,
                        palette: None,
                    });
                    for (name, _, graphic) in graphics(&colors) {
                        let ratio = graphic.contrast_ratio(&ground);
                        assert!(
                            ratio >= accent::GRAPHIC_MIN,
                            "{name} {ratio:.2} dark={dark_mode} {text_legibility:?} \
                             {accent_override:?}"
                        );
                    }
                }
            }
        }
    }
}
