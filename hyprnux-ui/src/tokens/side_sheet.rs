//! Side sheet tokens ([`crate::components::side_sheet`](mod@crate::components::side_sheet)): its
//! scrim, its shadows (black, stronger in dark mode, where a shadow needs
//! more to read) and its elevated fill's lift.
//!
//! The sheet keeps its own shadows beside [`crate::tokens::elevation`]'s:
//! those fall below a surface, the flush and drawer sheets cast theirs
//! sideways onto the page, and the inspector stacks two.

use iced::{Color, Shadow, Vector};

/// The scrim's and the shadows' ink, at each one's own alpha.
pub const SCRIM_INK: Color = Color::BLACK;

/// Scrim alpha at full progress (scaled by `p` while sliding). Light: it
/// only nudges the page back, the diffused shadow does the separating.
pub const SCRIM_ALPHA: f32 = 0.18;

/// The sheet's diffused shadow, cast toward the page on its left side.
/// Black; stronger in dark mode where a shadow needs more to read.
pub const SHADOW_ALPHA_DARK: f32 = 0.28;
pub const SHADOW_ALPHA_LIGHT: f32 = 0.18;
/// Horizontal offset (negative: to the left), no vertical component.
pub const SHADOW_OFFSET_X: f32 = -4.0;
/// Large blur: a soft falloff, never a hard edge.
pub const SHADOW_BLUR: f32 = 32.0;

/// Inspector: the two stacked shadows (ambient + contact), black.
pub const AMBIENT_SHADOW_ALPHA_DARK: f32 = 0.36;
pub const AMBIENT_SHADOW_ALPHA_LIGHT: f32 = 0.16;
pub const AMBIENT_SHADOW_OFFSET_Y: f32 = 12.0;
pub const AMBIENT_SHADOW_BLUR: f32 = 48.0;
pub const CONTACT_SHADOW_ALPHA_DARK: f32 = 0.24;
pub const CONTACT_SHADOW_ALPHA_LIGHT: f32 = 0.10;
pub const CONTACT_SHADOW_OFFSET_Y: f32 = 2.0;
pub const CONTACT_SHADOW_BLUR: f32 = 8.0;

/// Drawer: its scrim and deep shadow.
pub const DRAWER_SCRIM_ALPHA: f32 = 0.32;
pub const DRAWER_SHADOW_ALPHA_DARK: f32 = 0.40;
pub const DRAWER_SHADOW_ALPHA_LIGHT: f32 = 0.20;
pub const DRAWER_SHADOW_OFFSET_X: f32 = -8.0;
pub const DRAWER_SHADOW_BLUR: f32 = 40.0;

/// Elevated fill: how far the surface tint steps toward white (dark: one
/// step lighter than the page; light: near-white).
pub const ELEVATED_LIFT_DARK: f32 = 0.07;
pub const ELEVATED_LIFT_LIGHT: f32 = 0.90;

/// The sheet's diffused shadow, see the `SHADOW_*` constants.
pub fn sheet_shadow(dark: bool) -> Shadow {
    let alpha = if dark {
        SHADOW_ALPHA_DARK
    } else {
        SHADOW_ALPHA_LIGHT
    };
    Shadow {
        color: Color {
            a: alpha,
            ..SCRIM_INK
        },
        offset: Vector::new(SHADOW_OFFSET_X, 0.0),
        blur_radius: SHADOW_BLUR,
    }
}

pub fn ambient_shadow(dark: bool) -> Shadow {
    Shadow {
        color: Color {
            a: if dark {
                AMBIENT_SHADOW_ALPHA_DARK
            } else {
                AMBIENT_SHADOW_ALPHA_LIGHT
            },
            ..SCRIM_INK
        },
        offset: Vector::new(0.0, AMBIENT_SHADOW_OFFSET_Y),
        blur_radius: AMBIENT_SHADOW_BLUR,
    }
}

pub fn contact_shadow(dark: bool) -> Shadow {
    Shadow {
        color: Color {
            a: if dark {
                CONTACT_SHADOW_ALPHA_DARK
            } else {
                CONTACT_SHADOW_ALPHA_LIGHT
            },
            ..SCRIM_INK
        },
        offset: Vector::new(0.0, CONTACT_SHADOW_OFFSET_Y),
        blur_radius: CONTACT_SHADOW_BLUR,
    }
}

pub fn drawer_shadow(dark: bool) -> Shadow {
    Shadow {
        color: Color {
            a: if dark {
                DRAWER_SHADOW_ALPHA_DARK
            } else {
                DRAWER_SHADOW_ALPHA_LIGHT
            },
            ..SCRIM_INK
        },
        offset: Vector::new(DRAWER_SHADOW_OFFSET_X, 0.0),
        blur_radius: DRAWER_SHADOW_BLUR,
    }
}
