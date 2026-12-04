//! Keycap tokens ([`crate::components::keyboard_shortcut`]).

use iced::Color;

/// A key cap's fill: a faint lift on the page, white in dark mode and
/// black in light mode. A touch stronger than `hover_overlay`, so a cap
/// still reads as a key on a hovered row.
pub const FILL_DARK: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);
pub const FILL_LIGHT: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.06);
