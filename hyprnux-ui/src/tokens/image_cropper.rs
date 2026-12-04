//! Image cropper tokens ([`crate::components::image_cropper`]).
//!
//! [`crate::components::image_cropper`]: mod@crate::components::image_cropper

use iced::Color;

/// The crop circle's outline: a light edge that reads on any photo, in
/// both themes (the photo, not the theme, is what it sits on).
pub const OUTLINE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.85);
