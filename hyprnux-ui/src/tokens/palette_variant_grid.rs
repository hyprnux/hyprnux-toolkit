//! Palette variant grid tokens
//! ([`crate::components::palette_variant_grid`](mod@crate::components::palette_variant_grid)).

use iced::Color;

/// A tile with no preview yet: four neutral greys, one per swatch, light
/// to lighter, so the strip still reads as one large swatch and three
/// small ones.
pub const PLACEHOLDER_PRIMARY: Color = Color::from_rgba(0.55, 0.55, 0.55, 1.0);
pub const PLACEHOLDER_SECONDARY: Color = Color::from_rgba(0.62, 0.62, 0.62, 1.0);
pub const PLACEHOLDER_TERTIARY: Color = Color::from_rgba(0.69, 0.69, 0.69, 1.0);
pub const PLACEHOLDER_CONTAINER: Color = Color::from_rgba(0.76, 0.76, 0.76, 1.0);
