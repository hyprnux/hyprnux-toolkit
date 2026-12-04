//! App-icon tokens: the shape every app icon shares, and the hues
//! of the initial-letter tile that stands in for a missing one
//! ([`crate::components::app_icon_fallback`]).

use iced::Color;

/// Corner radius of an app icon, as a share of its side: the rounded
/// square of a macOS icon grid. [`app_icon_radius`] turns it into pixels.
pub const APP_ICON_CORNER: f32 = 0.225;

/// The corner radius of a `size`-px app icon. A real icon drawn by the
/// caller (a store card, an app picker) clips to it too, so a fallback tile
/// and the icon that later replaces it have the same outline.
pub fn app_icon_radius(size: f32) -> f32 {
    size * APP_ICON_CORNER
}

/// Hues of the initial-letter tile, one picked per app by a hash of its
/// name. Each is a starting point only: the tile darkens it until
/// `text_on_accent` on it reaches the theme's contrast target, so a pale hue
/// never carries an unreadable letter. No yellow: darkened that far it
/// turns to mud.
pub const APP_ICON_HUES: [Color; 8] = [
    Color::from_rgb8(0xE5, 0x48, 0x4D), // red
    Color::from_rgb8(0xF7, 0x6B, 0x15), // orange
    Color::from_rgb8(0x30, 0xA4, 0x6C), // green
    Color::from_rgb8(0x12, 0xA5, 0x94), // teal
    Color::from_rgb8(0x00, 0x90, 0xFF), // blue
    Color::from_rgb8(0x3E, 0x63, 0xDD), // indigo
    Color::from_rgb8(0x8E, 0x4E, 0xC6), // purple
    Color::from_rgb8(0xD6, 0x40, 0x9F), // pink
];

/// How far a hue sinks toward black in dark mode, before the contrast
/// step: a full-strength tile glares on a dark window.
pub const APP_ICON_DARK_DEEPEN: f32 = 0.15;

/// Size of the tile's letter, as a share of the tile's side.
pub const APP_ICON_GLYPH_SHARE: f32 = 0.5;

/// Contrast the tile's letter reaches against its fill: `accent_strong`'s
/// target (4.7:1) by default, AAA (7:1) once the text legibility setting
/// asks for darker ink.
pub fn app_icon_contrast(legibility: super::colors::TextLegibility) -> f32 {
    if legibility.darkens_text() {
        7.0
    } else {
        4.7
    }
}
