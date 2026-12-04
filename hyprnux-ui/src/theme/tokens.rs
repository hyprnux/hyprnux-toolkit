//! Token accessors and accessibility settings: spacing, radii, colors, motion,
//! sizing, roundness, glass intensity and the reduce/increase toggles.

use super::*;

impl HyprnuxTheme {
    pub fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    pub fn radii(&self) -> &Radii {
        &self.radii
    }

    pub fn colors(&self) -> &SemanticColors {
        &self.colors
    }

    /// The ink of every placeholder: a text field's hint, a select or
    /// shortcut field with no value yet, a time field's empty digits.
    /// `text_disabled`, about half-way between the value's ink and the
    /// field (the GNOME and macOS convention), so a hint never reads like a
    /// real value.
    pub fn placeholder_ink(&self) -> Color {
        self.colors.text_disabled
    }

    /// Resolves the motion tokens this session actually animates at: the
    /// shipped scale ([`Motion::default_scale`]) normally, or every
    /// duration at `0` ([`Motion::instant`]) while [`Self::reduce_motion`]
    /// is on. Every duration-driven transition in this crate reads its
    /// durations through here rather than a fixed constant
    /// (`primitives::glass_surface`/`glass_bubble`, via `internal::
    /// liquid_glass::program::GlassProgram`), so turning `reduce_motion`
    /// on alone is enough to make every one of them skip straight to its
    /// target state, with no per-callsite branching needed — see
    /// `GlassProgram::update`'s `duration > 0.0` check.
    pub fn motion(&self) -> Motion {
        if self.reduce_motion {
            Motion::instant()
        } else {
            self.motion
        }
    }

    pub fn sizing(&self) -> &Sizing {
        &self.sizing
    }

    // -- Roundness / material mode / contrast --

    pub fn roundness(&self) -> f32 {
        self.roundness
    }

    /// Sets the roundness scalar (`0.0..=1.5`, clamped) and rebuilds `radii()`
    /// so every consumer reading `theme.radii()`/`radii_for()` picks it up at
    /// once.
    pub fn set_roundness(&mut self, roundness: f32) {
        self.roundness = roundness.clamp(0.0, 1.5);
        self.radii = Radii::scaled(self.roundness);
    }

    pub fn glass_intensity(&self) -> GlassIntensity {
        self.glass_intensity
    }

    pub fn set_glass_intensity(&mut self, intensity: GlassIntensity) {
        self.glass_intensity = intensity;
    }

    /// Back-compat shim for the old continuous `vibrancy: 0.0..=1.0` scalar
    /// API: maps `v` to a [`GlassIntensity`] via
    /// [`GlassIntensity::from_vibrancy`] and sets it. Prefer
    /// [`Self::set_glass_intensity`] directly in new code.
    pub fn set_vibrancy(&mut self, vibrancy: f32) {
        self.glass_intensity = GlassIntensity::from_vibrancy(vibrancy.clamp(0.0, 1.0));
    }

    pub fn reduce_transparency(&self) -> bool {
        self.reduce_transparency
    }

    /// Accessibility override (macOS/GNOME "reduce transparency"): forces
    /// `material_mode()` to `Opaque` without touching `increase_contrast`.
    pub fn set_reduce_transparency(&mut self, enabled: bool) {
        self.reduce_transparency = enabled;
    }

    pub fn increase_contrast(&self) -> bool {
        self.increase_contrast
    }

    pub fn set_increase_contrast(&mut self, enabled: bool) {
        self.increase_contrast = enabled;
    }

    /// Whether the desktop's "Reduce motion" preference is on
    /// (`Appearance::reduce_motion`). [`Self::motion`] already collapses
    /// every duration to `0` while this is set, which is enough for any
    /// consumer that only ever animates by interpolating toward a
    /// duration-timed target (`internal::liquid_glass::program::
    /// GlassProgram`, behind `primitives::glass_surface`/`glass_bubble`).
    /// Exposed directly too for a primitive whose "reduced" state isn't
    /// just "instant" but a different rendering outright — see
    /// `primitives::spinner_animated`'s doc, which reads this to swap its
    /// continuously rotating arc for [`primitives::spinner`](crate::primitives::spinner)'s static
    /// glyph (no motion at all, not merely a very short spin).
    pub fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// Sets [`Self::reduce_motion`]. Normally set via
    /// [`Self::apply_appearance`] (`Appearance::reduce_motion`); exposed
    /// directly too so the showcase's `--reduce-motion` QA flag can
    /// override the cascade.
    pub fn set_reduce_motion(&mut self, enabled: bool) {
        self.reduce_motion = enabled;
    }

    /// Off by default: while the compositor glass is active
    /// (`has_blur`, `MaterialMode::Glass`), the window slab
    /// ([`Self::window_surface_style`], the `Base` layer `app_shell_composed` puts
    /// behind everything) draws no tint of its own, so the window's material
    /// is the hyprglass preset alone instead of the app's tint stacked on the
    /// preset's. Sidebar, cards and fields keep their own tiers. The opaque
    /// fallback is unchanged. Experimental, pending the owner's pick against
    /// the tinted slab.
    pub fn set_window_glass_only(&mut self, enabled: bool) {
        self.window_glass_only = enabled;
    }

    /// See [`Self::set_window_glass_only`].
    pub fn window_glass_only(&self) -> bool {
        self.window_glass_only
    }
}
