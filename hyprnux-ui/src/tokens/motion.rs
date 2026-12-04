/// Motion tokens for animation durations and easing.
/// Used by components that animate (spinner, progress, transitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    /// Fast transitions — hover, focus (100ms)
    pub duration_fast_ms: u64,
    /// Normal transitions — expand, collapse (200ms)
    pub duration_normal_ms: u64,
    /// Slow transitions — page transitions, modals (400ms)
    pub duration_slow_ms: u64,
}

impl Motion {
    pub(crate) fn default_scale() -> Self {
        Self {
            duration_fast_ms: 100,
            duration_normal_ms: 200,
            duration_slow_ms: 400,
        }
    }

    /// Every duration at `0` — the crate's "instant" equivalent, what
    /// [`crate::theme::HyprnuxTheme::motion`] resolves to while
    /// [`crate::theme::HyprnuxTheme::reduce_motion`] is on (the desktop's
    /// "Reduce motion" preference, `Appearance::reduce_motion`). Not a
    /// fourth speed alongside fast/normal/slow — every duration-driven
    /// transition in this crate already treats a `0`-or-below duration as
    /// "skip straight to the target state" (see `internal::liquid_glass::
    /// program::GlassProgram::update`'s `if duration > 0.0 { .. } else {
    /// progress = 1.0 }`), so zeroing every field here is enough to make
    /// every one of them instant, with no per-callsite branching needed.
    pub(crate) fn instant() -> Self {
        Self {
            duration_fast_ms: 0,
            duration_normal_ms: 0,
            duration_slow_ms: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scale_matches_the_documented_values() {
        let m = Motion::default_scale();
        assert_eq!(m.duration_fast_ms, 100);
        assert_eq!(m.duration_normal_ms, 200);
        assert_eq!(m.duration_slow_ms, 400);
    }

    #[test]
    fn instant_zeroes_every_duration() {
        let m = Motion::instant();
        assert_eq!(m.duration_fast_ms, 0);
        assert_eq!(m.duration_normal_ms, 0);
        assert_eq!(m.duration_slow_ms, 0);
    }

    #[test]
    fn instant_differs_from_the_default_scale() {
        assert_ne!(Motion::instant(), Motion::default_scale());
    }
}
