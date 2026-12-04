//! A plain, iced-free RGBA color type and the accent/semantic-color math
//! built on it, so a non-`iced` tool (`hyprnux-desktop-sync`, which writes
//! the GTK colors; later a portal daemon) can compute
//! exactly the same accent and semantic colors as every `hyprnux-ui` app,
//! without linking against `iced`.
//!
//! [`Rgba`] is the color representation the types of this crate that carry
//! colors are generic over (see [`semantic::SemanticColors`] and
//! [`crate::appearance::palette::Palette`]).
//! `hyprnux-ui` instantiates each of those with its own `iced::Color`
//! instead and provides the `Rgba <-> iced::Color` conversion itself (this
//! crate never depends on `iced`); see `hyprnux-ui`'s `appearance.rs` for
//! that bridge.
//!
//! ## Modules
//!
//! - [`accent`] — the accent-derivation math ported bit-for-bit from
//!   `hyprnux-shell/services/Appearance.qml` (`darken`/`withContrast`/
//!   `withContrastToward`), operating on [`Rgba`].
//! - [`semantic`] — [`semantic::SemanticColors`], generic over its color
//!   type, and [`semantic::SemanticColors::resolve_for`], the pure form of
//!   `hyprnux-ui`'s `theme::HyprnuxTheme::resolve_colors`.

pub mod accent;
pub mod semantic;

/// A plain sRGB color, `0.0..=1.0` per channel — this crate's only color
/// representation. Deliberately structurally identical to `iced::Color`
/// (same field names and order) so `hyprnux-ui`'s own `Rgba <-> iced::Color`
/// conversion is a trivial field-for-field copy, not a re-derivation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// Fully opaque (`a: 1.0`).
    pub const fn from_rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    /// Fully opaque, from 8-bit channels.
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        }
    }

    /// Parses `"#rrggbb"` (a leading `#` is optional) into an [`Rgba`].
    /// Returns `None` (rather than a gray placeholder) on anything
    /// malformed (non-ASCII included), so a caller can fall back to a
    /// theme-appropriate default instead of a jarring mid-gray.
    /// `hyprnux-ui`'s `appearance::parse_hex_color` delegates here.
    pub fn parse_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim_start_matches('#');
        // Hex digits only, checked before slicing by byte: a multibyte
        // character would otherwise split mid-char and panic, and
        // `from_str_radix` alone would also take a `+` sign.
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self::from_rgb8(r, g, b))
    }

    /// Formats this color's RGB as `"#RRGGBB"` (alpha ignored), the inverse
    /// of [`Self::parse_hex`]. It rounds exactly like
    /// `iced::Color::into_rgba8` (`(channel * 255.0).round() as u8`,
    /// saturating on out-of-range input), so a color formatted here matches
    /// one formatted through `iced`.
    pub fn format_hex(&self) -> String {
        let to_u8 = |c: f32| (c * 255.0).round() as u8;
        format!(
            "#{:02X}{:02X}{:02X}",
            to_u8(self.r),
            to_u8(self.g),
            to_u8(self.b)
        )
    }

    /// WCAG relative luminance of this color's RGB (alpha ignored), with
    /// the sRGB linearization threshold the shell uses (`0.04045`,
    /// `services/theme/ContrastMath.js`'s `linearizeChannel`). The one
    /// luminance every Hyprnux crate measures contrast with: `hyprnux-ui`'s
    /// audits and accent derivation both call it, so they never disagree.
    pub fn relative_luminance(&self) -> f32 {
        fn linearize(c: f32) -> f32 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linearize(self.r) + 0.7152 * linearize(self.g) + 0.0722 * linearize(self.b)
    }

    /// WCAG contrast ratio between this color and `other`, both opaque:
    /// `(L1 + 0.05) / (L2 + 0.05)` with `L1` the lighter. Always `>= 1.0`.
    /// Matches `Appearance.qml`'s `_contrastRatio`.
    pub fn contrast_ratio(&self, other: &Rgba) -> f32 {
        let (a, b) = (self.relative_luminance(), other.relative_luminance());
        let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
        (lighter + 0.05) / (darker + 0.05)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hex() {
        let c = Rgba::parse_hex("#4D8FEB").expect("valid hex");
        assert!((c.r - 0x4D as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn formats_hex_as_the_inverse_of_parse() {
        let c = Rgba::parse_hex("#4D8FEB").expect("valid hex");
        assert_eq!(c.format_hex(), "#4D8FEB");
    }

    #[test]
    fn relative_luminance_spans_black_to_white() {
        assert_eq!(Rgba::from_rgb(0.0, 0.0, 0.0).relative_luminance(), 0.0);
        assert!((Rgba::from_rgb(1.0, 1.0, 1.0).relative_luminance() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_malformed_hex() {
        assert!(Rgba::parse_hex("not-a-color").is_none());
        assert!(Rgba::parse_hex("#fff").is_none());
    }

    /// Six bytes that aren't six hex digits are rejected, a multibyte
    /// character that a byte slice would split included.
    #[test]
    fn rejects_non_ascii_and_signed_hex_without_panicking() {
        assert!(Rgba::parse_hex("#aé123").is_none());
        assert!(Rgba::parse_hex("#é1234").is_none());
        assert!(Rgba::parse_hex("#ab€d").is_none());
        assert!(Rgba::parse_hex("#+1+2+3").is_none());
        assert!(Rgba::parse_hex("4d8feb").is_some());
    }
}
