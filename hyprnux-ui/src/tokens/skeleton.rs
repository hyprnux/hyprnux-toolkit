//! Skeleton placeholder tokens ([`crate::primitives::skeleton_line`]
//! and its siblings): `text_primary` at these alphas over the surface the
//! skeleton sits on, and the band that sweeps across them.

use std::time::Duration;

/// The fill's alpha at the quiet end of its cycle.
pub const SKELETON_BASE: f32 = 0.07;

/// The fill's alpha at the bright end: the sweeping band's center.
pub const SKELETON_PEAK: f32 = 0.14;

/// One full cycle: slow enough to read as "waiting", not as a blink.
pub const SKELETON_PERIOD: Duration = Duration::from_millis(1600);

/// Half the sweeping band's width, in logical pixels. One band crosses the
/// whole view, so a short line and a wide block show it alike.
pub const SKELETON_SWEEP_HALF_WIDTH: f32 = 120.0;
