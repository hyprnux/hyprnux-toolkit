//! Count and status badge tokens: the small opaque pills a
//! navigation entry or an icon button carries
//! ([`crate::primitives::count_badge`](mod@crate::primitives::count_badge)). Sizes are in
//! [`crate::tokens::Sizing`] (`count_badge`, `badge_dot`,
//! `count_badge_glyph`).

/// How much `text_primary` tints the neutral badge's opaque ground (a text
/// badge, a quiet count): enough to read as a pill on the sidebar, light
/// enough that its ink keeps full contrast.
pub const BADGE_NEUTRAL_TINT: f32 = 0.14;

/// The highest count a badge spells out; past it the badge reads "99+".
pub const BADGE_MAX_COUNT: u32 = 99;

/// How much `text_primary` tints the track of an icon button's progress
/// ring: a faint full circle the accent arc runs over.
pub const BADGE_RING_TRACK_TINT: f32 = 0.18;

/// The stroke of an icon button's progress ring, in logical pixels.
pub const BADGE_RING_STROKE: f32 = 2.0;
