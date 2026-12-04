//! Corner-radius tokens, kept in this crate so `hyprnux-desktop-sync` scales
//! third-party radii with the same numbers every app uses.

/// Border radius tokens for consistent corner rounding.
#[derive(Debug, Clone, Copy)]
pub struct Radii {
    /// Sharp corners (0.0). Never scaled by roundness — chrome flush edges.
    pub none: f32,
    /// Subtle rounding (8.0 at roundness 1.0)
    pub small: f32,
    /// Standard rounding for cards, inputs (12.0 at roundness 1.0)
    pub medium: f32,
    /// Large rounding for dialogs, prominent surfaces (16.0 at roundness 1.0)
    pub large: f32,
    /// Fully rounded / capsule shape (999.0). Never scaled by roundness — chips/switches stay round.
    pub pill: f32,
}

impl Radii {
    /// The scale at roundness 1.0.
    pub fn default_scale() -> Self {
        Self::scaled(1.0)
    }

    /// Builds a radius scale for the given roundness `factor`.
    ///
    /// `factor` is clamped to `0.0..=1.5`. `0.0` collapses `small`/`medium`/`large`
    /// to true square corners, matching a literal "square" appearance preference.
    /// `none` and `pill` are exempt from scaling: flush chrome edges never grow
    /// corners, and pills/chips/switches never lose their capsule shape.
    pub fn scaled(factor: f32) -> Self {
        let f = factor.clamp(0.0, 1.5);
        Self {
            none: 0.0,
            small: 8.0 * f,
            medium: 12.0 * f,
            large: 16.0 * f,
            pill: 999.0,
        }
    }
}
