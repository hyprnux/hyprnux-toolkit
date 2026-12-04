//! `iced::Color` wrappers around `hyprnux-appearance`'s accent-derivation
//! math, which lives there so a non-`iced` tool (`hyprnux-desktop-sync`,
//! later a portal daemon) can reproduce the exact same
//! `accent`/`accentStrong` colors without linking `iced`. Every function
//! here takes and returns `iced::Color`; see
//! [`hyprnux_appearance::color::accent`] for the actual math (a bit-for-bit
//! port of `hyprnux-shell/services/Appearance.qml`'s `_darkenHex`/
//! `_withContrast`/`_contrastRatio`, and of `services/theme/ContrastMath.js`'s
//! `relativeLuminance`/`linearizeChannel`).
//!
//! See [`crate::theme::HyprnuxTheme::set_accent`] for how this feeds
//! [`crate::tokens::colors::SemanticColors`].

use iced::Color;

use crate::appearance::{from_rgba, to_rgba};

/// Darkens an opaque color toward black by `factor` (`0.0..=1.0`) — see
/// [`hyprnux_appearance::color::accent::darken`].
pub fn darken(c: Color, factor: f32) -> Color {
    from_rgba(hyprnux_appearance::color::accent::darken(
        to_rgba(c),
        factor,
    ))
}

/// Moves `background` toward black or white until `text` on it reaches
/// `target` WCAG contrast — see
/// [`hyprnux_appearance::color::accent::with_contrast`].
pub fn with_contrast(background: Color, text: Color, target: f32) -> Color {
    from_rgba(hyprnux_appearance::color::accent::with_contrast(
        to_rgba(background),
        to_rgba(text),
        target,
    ))
}

/// [`with_contrast`], but mixing toward `toward` instead of black or white —
/// see [`hyprnux_appearance::color::accent::with_contrast_toward`].
pub fn with_contrast_toward(background: Color, toward: Color, text: Color, target: f32) -> Color {
    from_rgba(hyprnux_appearance::color::accent::with_contrast_toward(
        to_rgba(background),
        to_rgba(toward),
        to_rgba(text),
        target,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tolerance for comparing against vectors computed independently in
    /// Python from the same math (`f64`, vs. this module's `f32`).
    const EPS: f32 = 1e-4;

    fn assert_close(a: Color, b: (f32, f32, f32)) {
        assert!((a.r - b.0).abs() < EPS, "r: {} vs {}", a.r, b.0);
        assert!((a.g - b.1).abs() < EPS, "g: {} vs {}", a.g, b.1);
        assert!((a.b - b.2).abs() < EPS, "b: {} vs {}", a.b, b.2);
    }

    /// Shipped default `appearance.accentColor` (`#4D8FEB`), darkened by the
    /// shell's own light-mode factor.
    #[test]
    fn darken_matches_qml_default_accent_light_mode() {
        let default_accent = Color::from_rgb8(0x4D, 0x8F, 0xEB);
        let darkened = darken(default_accent, 0.15);
        assert_close(darkened, (0.256_666_7, 0.476_666_7, 0.783_333_3));
    }

    #[test]
    fn darken_by_zero_is_identity() {
        let c = Color::from_rgb8(0x4D, 0x8F, 0xEB);
        assert_close(darken(c, 0.0), (c.r, c.g, c.b));
    }

    #[test]
    fn darken_by_one_is_black() {
        let c = Color::from_rgb8(0x4D, 0x8F, 0xEB);
        assert_close(darken(c, 1.0), (0.0, 0.0, 0.0));
    }

    /// `accentStrong` for the shipped default accent in dark mode (raw,
    /// undarkened `#4D8FEB`) against white `text_on_accent`, target `4.7`.
    #[test]
    fn with_contrast_matches_qml_default_accent_dark_mode() {
        let accent = Color::from_rgb8(0x4D, 0x8F, 0xEB);
        let strong = with_contrast(accent, Color::WHITE, 4.7);
        assert_close(strong, (0.245_343_1, 0.455_637_3, 0.748_774_5));
    }

    /// Same default accent, already darkened for light mode — the two
    /// starting points converge to (almost) the same `accentStrong`.
    #[test]
    fn with_contrast_matches_qml_default_accent_light_mode() {
        let accent = darken(Color::from_rgb8(0x4D, 0x8F, 0xEB), 0.15);
        let strong = with_contrast(accent, Color::WHITE, 4.7);
        assert_close(strong, (0.245_324_7, 0.455_603, 0.748_718_3));
    }

    /// A background that already clears the target contrast is returned
    /// completely unchanged.
    #[test]
    fn with_contrast_is_identity_when_already_passing() {
        let near_black = Color::from_rgb(0.05, 0.05, 0.05);
        assert_eq!(with_contrast(near_black, Color::WHITE, 4.5), near_black);
    }

    /// Moving toward white (dark `text`, `toward == 1.0`).
    #[test]
    fn with_contrast_moves_toward_white_for_dark_text() {
        let bg = Color::from_rgb(0.1, 0.1, 0.1);
        let lightened = with_contrast(bg, Color::BLACK, 4.5);
        assert_close(lightened, (0.455_517_6, 0.455_517_6, 0.455_517_6));
    }

    /// Both shipped token defaults (`SemanticColors::dark()`/`light_tuned()`'s
    /// own `accent` literals) already clear `4.7` against white
    /// `text_on_accent` — `accent_strong` must equal `accent` exactly for
    /// both, so today's shipped look is pixel-identical with no override set
    /// (see `theme::HyprnuxTheme::resolve_colors`'s doc).
    #[test]
    fn token_defaults_already_clear_accent_strong_target() {
        let dark_accent = Color::from_rgba(0.12, 0.34, 0.78, 1.0);
        assert_eq!(with_contrast(dark_accent, Color::WHITE, 4.7), dark_accent);

        let light_accent = Color::from_rgba(0.20, 0.44, 0.82, 1.0);
        assert_eq!(with_contrast(light_accent, Color::WHITE, 4.7), light_accent);
    }

    /// This crate's own `iced::Color` wrapper round-trips the same
    /// `docs/accent-vectors.json` vectors as `hyprnux_appearance::color::
    /// accent`'s own test — the file lives there
    /// (`hyprnux-appearance/docs/accent-vectors.json`); this just
    /// guards the `Rgba <-> iced::Color` bridge, not the math itself.
    #[test]
    fn accent_vectors_match_expected() {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct VectorFile {
            with_contrast: Vec<WithContrast>,
            with_contrast_toward: Vec<WithContrastToward>,
        }
        #[derive(serde::Deserialize)]
        struct WithContrast {
            name: String,
            background: String,
            text: [f32; 3],
            target: f32,
            expected: (f32, f32, f32),
        }
        #[derive(serde::Deserialize)]
        struct WithContrastToward {
            name: String,
            background: String,
            toward: String,
            text: [f32; 3],
            target: f32,
            expected: (f32, f32, f32),
        }

        let hex = |h: &str| crate::appearance::parse_hex_color(h).expect("vector hex color");
        let rgb = |c: [f32; 3]| Color::from_rgb(c[0], c[1], c[2]);
        let file: VectorFile = serde_json::from_str(include_str!(
            "../../../hyprnux-appearance/docs/accent-vectors.json"
        ))
        .expect("accent-vectors.json is valid JSON");

        for v in file.with_contrast {
            let got = with_contrast(hex(&v.background), rgb(v.text), v.target);
            assert_close_tolerance(got, v.expected, 5e-4, &v.name);
        }
        for v in file.with_contrast_toward {
            let got =
                with_contrast_toward(hex(&v.background), hex(&v.toward), rgb(v.text), v.target);
            assert_close_tolerance(got, v.expected, 5e-4, &v.name);
        }
    }

    fn assert_close_tolerance(a: Color, b: (f32, f32, f32), eps: f32, name: &str) {
        assert!(
            (a.r - b.0).abs() < eps && (a.g - b.1).abs() < eps && (a.b - b.2).abs() < eps,
            "{name}: ({}, {}, {}) vs {b:?}",
            a.r,
            a.g,
            a.b
        );
    }
}
