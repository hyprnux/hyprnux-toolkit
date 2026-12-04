//! The filter chips' own numbers ([`crate::primitives::removable_chip`],
//! [`crate::primitives::add_chip`]).

/// How much of the accent a removable chip's outline keeps: enough to set
/// the pill apart from a neutral one, under its own label.
pub const REMOVABLE_BORDER_ALPHA: f32 = 0.55;

/// The add chip's dashed outline, in logical px: dash, gap.
pub const ADD_DASH: [f32; 2] = [4.0, 3.0];

/// A toggle pill's switch, against `Sizing::toggle_size`: small enough to
/// sit in a control-height pill beside its icon and label.
pub const TOGGLE_PILL_SWITCH: f32 = 0.8;
