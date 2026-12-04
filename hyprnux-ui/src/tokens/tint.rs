//! The numbers of a tint drawn from an image ([`crate::tint`]).

/// How much of the window's tint a stop takes in, in the dark theme:
/// enough that a vivid icon sits in the window, not on it.
pub const SOFTEN_DARK: f32 = 0.35;

/// The same in the light theme.
pub const SOFTEN_LIGHT: f32 = 0.25;

/// How far the gradient's second stop fades into the window's tint.
pub const FADE: f32 = 0.5;

/// How much of the window's tint a tinted tile (a sidebar entry's icon
/// tile) takes in, in the dark theme.
pub const TILE_SOFTEN_DARK: f32 = 0.15;

/// A tinted tile takes a white glyph from this ratio of white on it
/// (before the fill is darkened to the icon floor), a black one below.
pub const TILE_WHITE_FROM: f32 = 2.0;

/// A tinted band's gradient angle: its first stop (the icon's colour) on
/// the left, fading to the right (`Tint::gradient`'s measure).
pub const BAND_ANGLE: f32 = std::f32::consts::FRAC_PI_2;

/// The opacity a tinted band's secondary text starts from (a summary, a
/// meta line), raised where the tint needs it.
pub const BAND_SECONDARY_ALPHA: f32 = 0.85;

/// The ratio a tinted band's secondary text holds on the whole gradient:
/// WCAG AA for body text.
pub const BAND_SECONDARY_CONTRAST: f32 = 4.5;
