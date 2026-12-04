//! Color picker tokens ([`crate::components::color_picker`]).

use iced::Color;

/// A swatch whose preset is not a color (a typo in a manifest): mid-grey.
pub const FALLBACK: Color = Color::from_rgb(0.5, 0.5, 0.5);

/// The active swatch's ring: white, on the swatch's own color.
pub const ACTIVE_RING: Color = Color::WHITE;

/// A dimmed swatch's 1 px outline: `text_tertiary` at this alpha, at least
/// 3:1 on every opaque card in both modes, so a light preset on a
/// light card keeps its edge once its fill is dimmed. A plain line, never
/// the active ring.
pub const DISABLED_OUTLINE_ALPHA: f32 = 0.75;
