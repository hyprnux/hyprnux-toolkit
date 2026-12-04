//! Real in-app liquid glass: a `shader::Primitive` that samples the pixels
//! the app itself already painted beneath a widget's bounds this frame —
//! CSS `backdrop-filter` semantics — instead of a screen capture of the
//! compositor's output (`internal::liquid_glass`, unchanged, still used for
//! whole-window/whole-surface glass where sampling the *desktop* behind the
//! window, not just the app's own content, is the point).
//!
//! Mechanism: `iced_widget::stack!` gives every child its own fully-drawn
//! `Layer`; a glass widget placed in a later layer than the content behind
//! it gets, at `Primitive::render()` time, a `wgpu::Texture` (patched into
//! `iced_wgpu` — see `vendor/iced_wgpu-0.14.0/PATCH.md`) already containing
//! that content, copies the region under its own bounds into a scratch
//! texture, real-gaussian-blurs it, and runs the hyprglass-ported
//! SDF-refraction/fresnel/specular/bevel shader over it. See
//! `primitive.rs` for the per-frame algorithm and its cost, `pipeline.rs`
//! for why it allocates fresh GPU resources per instance per frame rather
//! than caching them on the shared `Pipeline`, and `preset.rs` for the
//! hyprglass-mirrored parameter set.
//!
//! Known limitation (stated up front, not hidden): the *desktop* behind the
//! app's own window is only ever visible through hyprglass's own glass on
//! the window as a whole — this widget cannot refract or re-blur the
//! desktop a second time, only the app's own already-composited pixels.
//! For a floating toolbar over in-app scrollable content that's exactly
//! backdrop-filter parity; it is not "see-through to the desktop."

pub(crate) mod pipeline;
pub(crate) mod preset;
pub(crate) mod primitive;
pub(crate) mod program;

pub use preset::GlassPreset;
pub(crate) use program::BackdropGlassProgram;
