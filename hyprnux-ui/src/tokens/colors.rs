//! `iced::Color`-typed semantic color palette — the fields,
//! `dark()`/`light_tuned()`/`resolve()` and their doc comments live in
//! `hyprnux_appearance::color::semantic` (generic over the color type) so a
//! non-`iced` tool can compute the exact same colors; this module is just
//! the `iced::Color` alias plus the small free functions
//! `theme::HyprnuxTheme` calls in place of inherent methods (an inherent
//! impl can't be added here — `SemanticColors` is a type alias to a foreign
//! generic type, see [`hyprnux_appearance::color::semantic`]'s own doc).

use iced::Color;

pub use hyprnux_appearance::appearance::TextLegibility;
pub use hyprnux_appearance::color::semantic::SemanticColor;

use crate::appearance::{from_rgba, to_rgba};

/// This crate's concrete semantic palette — `hyprnux_appearance::color::
/// semantic::SemanticColors<Rgba>` instantiated with `iced::Color`. See
/// [`hyprnux_appearance::color::semantic`]'s module doc for why the struct
/// itself lives there.
pub type SemanticColors = hyprnux_appearance::color::semantic::SemanticColors<Color>;

/// `SemanticColors::dark()`, in `iced::Color` — see
/// [`hyprnux_appearance::color::semantic::SemanticColors::dark`].
pub(crate) fn dark() -> SemanticColors {
    hyprnux_appearance::color::semantic::SemanticColors::dark().map(from_rgba)
}

/// `SemanticColors::light_tuned(legibility)`, in `iced::Color` — see
/// [`hyprnux_appearance::color::semantic::SemanticColors::light_tuned`].
/// `#[cfg(test)]`: `resolve_for` below is the only non-test caller of the
/// underlying core resolution, and it always goes through
/// [`hyprnux_appearance::color::semantic::SemanticColors::resolve_for`]
/// directly rather than this wrapper — this exists only so this module's
/// own tests can exercise the bare `light_tuned` path (no override, no
/// palette) without going through the full `resolve_for` plumbing.
#[cfg(test)]
fn light_tuned(legibility: TextLegibility) -> SemanticColors {
    hyprnux_appearance::color::semantic::SemanticColors::light_tuned(legibility).map(from_rgba)
}

/// [`crate::theme::HyprnuxTheme::resolve_colors`]'s inputs, in `iced::Color`
/// — converts to [`hyprnux_appearance::color::semantic::ResolveInputs`] and
/// back. See that function's own doc for the exact resolution rules; this
/// is purely the `Rgba <-> iced::Color` bridge around it.
pub(crate) fn resolve_for(
    dark_mode: bool,
    text_legibility: TextLegibility,
    accent_override: Option<Color>,
    color_scheme_source: hyprnux_appearance::appearance::ColorSchemeSource,
    palette: Option<&crate::appearance::Palette>,
) -> SemanticColors {
    let palette_rgba = palette.map(|p| p.map_colors(to_rgba));
    let inputs = hyprnux_appearance::color::semantic::ResolveInputs {
        dark_mode,
        text_legibility,
        accent_override: accent_override.map(to_rgba),
        color_scheme_source,
        palette: palette_rgba.as_ref(),
    };
    hyprnux_appearance::color::semantic::SemanticColors::resolve_for(inputs).map(from_rgba)
}

#[cfg(test)]
mod text_legibility_tests {
    use super::*;

    #[test]
    fn standard_matches_the_original_shipped_values() {
        // Locks in the exact literals this crate shipped before
        // `TextLegibility` existed — a regression here means `Standard`
        // silently stopped being "today's look, unchanged".
        let standard = light_tuned(TextLegibility::Standard);
        assert_eq!(
            standard.text_secondary,
            Color::from_rgba(0.24, 0.24, 0.30, 1.0)
        );
        assert_eq!(
            standard.text_tertiary,
            Color::from_rgba(0.34, 0.34, 0.36, 1.0)
        );
        assert_eq!(
            standard.text_disabled,
            Color::from_rgba(0.50, 0.50, 0.55, 1.0)
        );
    }

    #[test]
    fn enhanced_and_maximum_darken_the_muted_ink_scale() {
        let standard = light_tuned(TextLegibility::Standard);
        for legibility in [TextLegibility::Enhanced, TextLegibility::Maximum] {
            let tuned = light_tuned(legibility);
            assert!(
                to_rgba(tuned.text_secondary).relative_luminance()
                    < to_rgba(standard.text_secondary).relative_luminance()
            );
            assert!(
                to_rgba(tuned.text_tertiary).relative_luminance()
                    < to_rgba(standard.text_tertiary).relative_luminance()
            );
            assert!(
                to_rgba(tuned.text_disabled).relative_luminance()
                    < to_rgba(standard.text_disabled).relative_luminance()
            );
        }
    }

    #[test]
    fn enhanced_and_maximum_share_the_same_darkened_scale() {
        let enhanced = light_tuned(TextLegibility::Enhanced);
        let maximum = light_tuned(TextLegibility::Maximum);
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

    /// Dark mode's off-track is the token's 24 % white, not
    /// `hover_overlay`'s 6 %.
    #[test]
    fn dark_is_the_lifted_white() {
        let colors = dark();
        assert_eq!(
            colors.toggle_track_off,
            Color::from_rgba(1.0, 1.0, 1.0, 0.24)
        );
        assert_ne!(colors.toggle_track_off, colors.hover_overlay);
    }

    /// Light mode's off-track is opaque (alpha 1.0) and distinct from
    /// `hover_overlay` — the near-white translucent fill this replaces.
    #[test]
    fn light_is_opaque_and_distinct_from_hover_overlay() {
        let light = light_tuned(TextLegibility::Standard);
        assert_eq!(light.toggle_track_off.a, 1.0);
        assert_ne!(light.toggle_track_off, light.hover_overlay);
    }

    /// Same value across every `TextLegibility` variant — this token isn't
    /// part of the muted-ink scale that fn parameterizes.
    #[test]
    fn light_is_the_same_across_text_legibility_variants() {
        let standard = light_tuned(TextLegibility::Standard);
        for legibility in [TextLegibility::Enhanced, TextLegibility::Maximum] {
            let tuned = light_tuned(legibility);
            assert_eq!(tuned.toggle_track_off, standard.toggle_track_off);
        }
    }
}

#[cfg(test)]
mod accent_tests {
    use super::*;

    /// `chrome_pin` always mirrors `accent` — see that field's doc — for
    /// both shipped palettes, not just re-derived once `HyprnuxTheme::
    /// set_accent` runs.
    #[test]
    fn chrome_pin_mirrors_accent() {
        let colors = dark();
        assert_eq!(colors.chrome_pin, colors.accent);
        let light = light_tuned(TextLegibility::Standard);
        assert_eq!(light.chrome_pin, light.accent);
    }

    /// Both shipped token defaults already clear `accentStrong`'s `4.7:1`
    /// target against `text_on_accent`, so `accent_strong == accent` with no
    /// override — today's shipped look is unchanged (see
    /// `theme::HyprnuxTheme::resolve_colors`'s doc).
    #[test]
    fn accent_strong_matches_accent_for_shipped_defaults() {
        let colors = dark();
        assert_eq!(colors.accent_strong, colors.accent);
        let light = light_tuned(TextLegibility::Standard);
        assert_eq!(light.accent_strong, light.accent);
    }

    /// `accent_container` is `accent` at 18% alpha, matching
    /// `components::layout::nav_button_style`'s own literal, for both
    /// shipped palettes.
    #[test]
    fn accent_container_is_accent_at_18_percent_alpha() {
        let colors = dark();
        assert_eq!(
            colors.accent_container,
            Color {
                a: 0.18,
                ..colors.accent
            }
        );
        let light = light_tuned(TextLegibility::Standard);
        assert_eq!(
            light.accent_container,
            Color {
                a: 0.18,
                ..light.accent
            }
        );
    }
}
