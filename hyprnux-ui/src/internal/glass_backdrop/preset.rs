//! Parameters for the backdrop-sampling liquid glass effect, mirroring the
//! hyprglass plugin presets (declared with `hyprglass.preset(...)`, in
//! Hyprnux in the user file `~/.config/hypr/custom/general.lua`)
//! field-for-field where an in-app widget has an equivalent (mask/layer/
//! self-sample fields are compositor-only and dropped).

use crate::tokens::glass::MenuMaterial;

/// Splits a hyprglass `0xRRGGBBAA` packed color into `(rgb, alpha)`, both
/// normalized to `0.0..=1.0` — matches `GlassRenderer::applyGlassEffect`'s
/// unpacking of `tint_color`/`fresnel_color`/`bevel_color`.
pub(crate) fn from_argb(packed: u32) -> ([f32; 3], f32) {
    let r = ((packed >> 24) & 0xFF) as f32 / 255.0;
    let g = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let b = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let a = (packed & 0xFF) as f32 / 255.0;
    ([r, g, b], a)
}

/// Full parameter set for one liquid-glass draw. Every field corresponds to
/// a hyprglass shader uniform (see
/// the hyprglass plugin's `liquidglass.frag`);
/// values are plain floats here (no sentinel/inheritance system — this is a
/// single flattened preset, not hyprglass's tiered global/theme/preset
/// override chain).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassPreset {
    // ---- Shape ----
    pub corner_radius: f32,
    /// Superellipse exponent for the rounded-rect SDF (`p` in `lpNorm`).
    /// `2.0` is a normal circular corner; higher values square it off.
    pub rounding_power: f32,
    /// Edge bezel width as a fraction of `min(width, height)`.
    pub edge_thickness: f32,

    // ---- Frosted blur (real 2-pass gaussian, ping-ponged `blur_iterations`
    // times, unlike hyprglass's compositor-side pass this runs on the
    // backdrop snapshot copied out of the app's own frame) ----
    pub blur_strength: f32,
    pub blur_iterations: u32,

    // ---- Refraction / lensing ----
    pub refraction_strength: f32,
    /// 0 = pull straight toward the widget's center; 1 = flow along the
    /// nearest edge instead (hyprglass `refraction_flow`).
    pub refraction_flow: f32,
    /// 0 = refraction confined to a thin rim; 1 = spread across the whole
    /// edge falloff (hyprglass `refraction_spread`).
    pub refraction_spread: f32,
    pub chromatic_aberration: f32,
    /// Subtle center dome magnification (hyprglass `lens_distortion`).
    pub lens_distortion: f32,

    // ---- Fresnel rim glow ----
    pub fresnel_strength: f32,
    /// 0 = white rim; 1 = rim tinted by the backdrop's own hue.
    pub fresnel_tint: f32,
    pub fresnel_color: [f32; 3],
    pub fresnel_color_alpha: f32,

    // ---- Specular highlight ----
    pub specular_strength: f32,
    /// Clockwise degrees from straight-up; `0.0` = classic top highlight.
    pub specular_angle: f32,

    // ---- Bevel (thin lit edge line) ----
    pub bevel_strength: f32,
    pub bevel_size: f32,
    /// 0 = white/bevel_color bevel; 1 = tinted by the backdrop's own hue.
    pub bevel_tint: f32,
    pub bevel_color: [f32; 3],
    pub bevel_color_alpha: f32,
    pub bevel_angle: f32,
    pub bevel_shadow: f32,

    // ---- Tint / opacity ----
    pub glass_opacity: f32,
    pub tint_color: [f32; 3],
    pub tint_alpha: f32,

    // ---- Frosted tone mapping ----
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,
    pub adaptive_dim: f32,
    pub adaptive_boost: f32,

    // ---- Compositing ----
    /// Keeps the alpha of the frame under the glass. Off, the glass covers its bounds at
    /// `glass_opacity`: over a translucent window it paints every pixel opaque (its colour
    /// times the window's alpha), so the desktop behind the window does not show. On, it
    /// unpremultiplies what it samples before the tone mapping and composites its colour at
    /// that alpha (times `glass_opacity`), so a translucent window stays translucent through
    /// it. Off in every built-in preset and in [`Self::from_material`]: only a caller that asks
    /// for it gets it ([`Self::with_keep_backdrop_alpha`]).
    pub keep_backdrop_alpha: bool,
}

/// Rewrites a `0..360` plugin angle back into the signed `-180.0..=180.0`
/// range this shader's own hand-written presets use (`-45.0` for
/// "top-left", not `315.0`) — the inverse of [`crate::glass::normalize_angle`],
/// needed only at the plugin -> in-app boundary ([`GlassPreset::from_material`]).
fn unnormalize_angle(degrees: f32) -> f32 {
    if degrees > 180.0 {
        degrees - 360.0
    } else {
        degrees
    }
}

impl GlassPreset {
    /// Builds a [`GlassPreset`] from a resolved [`crate::glass::FlatMaterial`]
    /// — the **one place** that bridges hyprglass's own plugin units
    /// (exactly what a `hyprglass.preset(...)` Lua call takes) into this
    /// shader's in-app units. Two units differ from the plugin's own convention, both
    /// because the plugin and this shader scale the same conceptual knob
    /// differently for their own rendering paths, not because either is
    /// "wrong":
    ///
    /// - **Blur.** The plugin's blur radius in px is `blur_strength * 12.0`
    ///   (the compositor-side blur pass); this shader's own is
    ///   `blur_strength * 9.0` (see `glass_backdrop::primitive`'s
    ///   `blur_radius_px`). So the in-app `blur_strength` this returns is
    ///   the plugin's own value scaled by `12.0 / 9.0` — the two radii, in
    ///   actual pixels, then agree.
    /// - **Angles.** The plugin has no negative-angle sentinel (`0..360`
    ///   only — see [`crate::glass::normalize_angle`]'s doc), while this
    ///   shader (every hand-written preset in this file) uses the signed
    ///   range "clockwise degrees from straight-up" reads most naturally in
    ///   (`-45.0` for "top-left", not `315.0`) — [`unnormalize_angle`]
    ///   rewrites a normalized angle back into that range.
    ///
    /// Every other field this shader has a use for is a **direct,
    /// unit-for-unit copy** — `edge_thickness` included (it feels different
    /// on a small pill than on a full window, but that is not a numeric
    /// mismatch; no conversion applies). Packed `0xRRGGBBAA` colors split
    /// into `(rgb, alpha)` through [`from_argb`], same as every hand-written
    /// preset in this file — an 8-bit alpha/color channel, so round-tripping
    /// an arbitrary decimal (e.g. this crate's own hand-picked `0.94`)
    /// through it can only ever land within `1/255` (≈0.00392), never
    /// exactly — see this module's `from_material_matches_todays_call_sites_
    /// at_default` test for the tolerance this implies.
    ///
    /// `self_sample`, the edge lens, focus light and frost fields
    /// (compositor-only) and every field this struct lacks (mask/layer
    /// fields) are simply not read. `corner_radius` isn't part
    /// of [`crate::glass::FlatMaterial`] at all — the plugin derives it from
    /// Hyprland's own window rounding or `subsurfaces:radius`, never a
    /// per-preset value — so every caller chains [`Self::with_corner_radius`]
    /// on the result, exactly as it already does with every hand-written
    /// preset above; `rounding_power` likewise has no plugin counterpart, so
    /// this always sets the same `2.0` every built-in material in this crate
    /// uses (there is no caller convention to override it, unlike
    /// `corner_radius`).
    pub fn from_material(material: &crate::glass::FlatMaterial) -> Self {
        let (fresnel_color, fresnel_color_alpha) = from_argb(material.fresnel_color);
        let (bevel_color, bevel_color_alpha) = from_argb(material.bevel_color);
        let (tint_color, tint_alpha) = from_argb(material.tint_color);

        Self {
            // Not part of `FlatMaterial` — see this fn's own doc.
            corner_radius: 0.0,
            rounding_power: 2.0,
            edge_thickness: material.edge_thickness,

            blur_strength: material.blur_strength * (12.0 / 9.0),
            blur_iterations: material.blur_iterations,

            refraction_strength: material.refraction_strength,
            refraction_flow: material.refraction_flow,
            refraction_spread: material.refraction_spread,
            chromatic_aberration: material.chromatic_aberration,
            lens_distortion: material.lens_distortion,

            fresnel_strength: material.fresnel_strength,
            fresnel_tint: material.fresnel_tint,
            fresnel_color,
            fresnel_color_alpha,

            specular_strength: material.specular_strength,
            specular_angle: unnormalize_angle(material.specular_angle),

            bevel_strength: material.bevel_strength,
            bevel_size: material.bevel_size,
            bevel_tint: material.bevel_tint,
            bevel_color,
            bevel_color_alpha,
            bevel_angle: unnormalize_angle(material.bevel_angle),
            bevel_shadow: material.bevel_shadow,

            glass_opacity: material.glass_opacity,
            tint_color,
            tint_alpha,

            brightness: material.brightness,
            contrast: material.contrast,
            saturation: material.saturation,
            vibrancy: material.vibrancy,
            vibrancy_darkness: material.vibrancy_darkness,
            adaptive_dim: material.adaptive_dim,
            adaptive_boost: material.adaptive_boost,
            keep_backdrop_alpha: false,
        }
    }

    /// Sets [`Self::keep_backdrop_alpha`] on an otherwise-unmodified preset.
    pub fn with_keep_backdrop_alpha(mut self, keep: bool) -> Self {
        self.keep_backdrop_alpha = keep;
        self
    }

    /// Overrides `corner_radius` on an otherwise-unmodified preset.
    ///
    /// Every `*_panel`/`*_pill`/`*_bar` caller that draws its own border or
    /// bevel overlay on top of `glass_panel` (`components::action_bar`,
    /// `components::menu_button`, `components::window_chrome`'s capsule
    /// cluster) must build its preset through this so the overlay's own
    /// radius and the shape the fallback shader actually draws never
    /// drift apart — the fallback path's `corner_radius` is otherwise
    /// whatever the base preset (e.g. `clear`) hardcodes, which has no
    /// reason to match a given call site's intended shape (a flush,
    /// square-cornered `ActionBarStyle::FullWidth` bar vs. a fully round
    /// pill both start from the same `clear()`). The shader itself clamps
    /// `corner_radius` to `min(width, height) / 2` (see
    /// `glass_backdrop::shader.wgsl`'s `rounded_box_sdf`), so passing a
    /// large value such as `Radii::pill` (999.0) still renders a correct
    /// capsule rather than an oversized/negative radius.
    ///
    /// Only covers the **fallback** shader path — see
    /// `primitives::glass::compositor_glass_active`'s doc for why the real
    /// compositor path (`components::glass_item`) has no per-item radius
    /// at all yet, and how its callers should handle that instead.
    pub fn with_corner_radius(mut self, corner_radius: f32) -> Self {
        self.corner_radius = corner_radius;
        self
    }

    /// Direct port of a reference `hyprglass.preset("window", ...)`, minus
    /// `self_sample` (compositor only). Its values were tuned by eye against
    /// the real hyprglass plugin.
    pub fn hyprglass_window(dark: bool) -> Self {
        let (fresnel_color, fresnel_color_alpha) = from_argb(0xffffff00);
        let (bevel_color, bevel_color_alpha) = from_argb(0x00000000);
        let (tint_color, tint_alpha) = if dark {
            from_argb(0x4a5b6f22)
        } else {
            from_argb(0xdcedff4a)
        };

        Self {
            corner_radius: 24.0,
            rounding_power: 2.0,
            edge_thickness: 0.02,

            blur_strength: 1.4,
            blur_iterations: 2,

            refraction_strength: 2.0,
            refraction_flow: 0.7,
            refraction_spread: 1.0,
            chromatic_aberration: 0.0,
            lens_distortion: 0.4,

            fresnel_strength: 0.3,
            fresnel_tint: 0.0,
            fresnel_color,
            fresnel_color_alpha,

            specular_strength: 1.2,
            specular_angle: 0.0,

            bevel_strength: 0.5,
            bevel_size: 4.0,
            bevel_tint: 0.5,
            bevel_color,
            bevel_color_alpha,
            bevel_angle: 315.0,
            bevel_shadow: 0.0,

            glass_opacity: 1.0,
            tint_color,
            tint_alpha,

            brightness: if dark { 0.76 } else { 1.1 },
            contrast: if dark { 1.1 } else { 0.9 },
            saturation: if dark { 0.6 } else { 0.9 },
            vibrancy: if dark { 1.5 } else { 0.12 },
            vibrancy_darkness: 0.0,
            adaptive_dim: if dark { 0.2 } else { 0.05 },
            adaptive_boost: if dark { 0.04 } else { 0.1 },
            keep_backdrop_alpha: false,
        }
    }

    /// Direct port of the user's `hyprglass.preset("ui", ...)` — the preset
    /// hyprglass applies to Quickshell layer surfaces (bezel, launcher,
    /// notifications), i.e. the closest existing analogue to an in-app UI
    /// element rather than a whole window.
    pub fn hyprglass_ui() -> Self {
        let (tint_color, tint_alpha) = from_argb(0x6d9eef12);
        let (fresnel_color, fresnel_color_alpha) = from_argb(0xffffff00);
        let (bevel_color, bevel_color_alpha) = from_argb(0x00000000);

        Self {
            corner_radius: 16.0,
            rounding_power: 2.0,
            edge_thickness: 0.06,

            blur_strength: 1.0,
            blur_iterations: 2,

            refraction_strength: 0.1,
            refraction_flow: 0.0,
            refraction_spread: 1.0,
            chromatic_aberration: 0.1,
            lens_distortion: 0.5,

            fresnel_strength: 0.2,
            fresnel_tint: 0.0,
            fresnel_color,
            fresnel_color_alpha,

            specular_strength: 0.2,
            specular_angle: 0.0,

            bevel_strength: 0.0,
            bevel_size: 4.0,
            bevel_tint: 0.5,
            bevel_color,
            bevel_color_alpha,
            bevel_angle: 315.0,
            bevel_shadow: 0.0,

            glass_opacity: 1.0,
            tint_color,
            tint_alpha,

            brightness: 1.0,
            contrast: 1.0,
            saturation: 0.9,
            vibrancy: 0.5,
            vibrancy_darkness: 0.5,
            adaptive_dim: 0.2,
            adaptive_boost: 0.2,
            keep_backdrop_alpha: false,
        }
    }

    /// Apple-like alternative to the two faithful hyprglass ports above —
    /// designed, not ported from a reference preset. Goal: very light tint, light blur, strong
    /// edge refraction/lensing, a clearly visible specular highlight from
    /// the top-left, a visible fresnel rim, and `saturation`/`brightness`
    /// left near-neutral so the backdrop's own colors stay vivid through
    /// the glass instead of being darkened/muted into a tinted blob —
    /// `adaptive_dim` is the one knob nudged per-theme, only as needed for
    /// label contrast.
    pub fn clear(dark: bool) -> Self {
        Self {
            corner_radius: 24.0,
            rounding_power: 2.0,
            // hyprglass's own presets (0.02-0.06) are fractions of a
            // *window's* min-dimension — hundreds of pixels, so even a
            // small fraction is a many-pixel bezel. Our pills are
            // 36-170px; the same fraction would be a sub-pixel bezel where
            // every edge effect (fresnel/specular/bevel all gate on
            // `edge_proximity`, which decays to ~0 within one
            // `edge_thickness * min_dim` of the boundary) is invisible.
            // 0.1 keeps the lensing local on pill-sized glass; 0.3 makes
            // the lens sample the far side.
            edge_thickness: 0.1,

            blur_strength: 0.5,
            blur_iterations: 1,

            // At 3.5 with spread 0.55 the rim would pull content from 175px
            // away across ~75% of a 48px pill, mirroring the cards beside it
            // so one pill reads as two stacked pieces of glass. 2.0 and a
            // rim-only window (spread 0: nothing past ~3x the bezel) keep the
            // liquid rim and leave the middle of the pill undistorted.
            refraction_strength: 2.0,
            refraction_flow: 0.3,
            refraction_spread: 0.0,
            chromatic_aberration: 0.15,
            lens_distortion: 0.5,

            fresnel_strength: 1.1,
            fresnel_tint: 0.0,
            fresnel_color: [1.0, 1.0, 1.0],
            fresnel_color_alpha: 0.0,

            specular_strength: 1.8,
            // Clockwise degrees from straight-up; -45 points the highlight
            // to the top-left.
            specular_angle: -45.0,

            bevel_strength: 0.35,
            bevel_size: 3.0,
            bevel_tint: 0.0,
            bevel_color: [1.0, 1.0, 1.0],
            bevel_color_alpha: 0.0,
            bevel_angle: -45.0,
            bevel_shadow: 0.15,

            glass_opacity: 1.0,
            tint_color: [1.0, 1.0, 1.0],
            tint_alpha: if dark { 0.05 } else { 0.08 },

            brightness: if dark { 1.05 } else { 1.02 },
            contrast: 1.0,
            saturation: 1.0,
            vibrancy: 0.15,
            vibrancy_darkness: 0.0,
            // The lightest value that still reads as "Clear". Its contrast
            // ratio is reported, not force-fixed: pushing this further to
            // hit 4.5:1 loses the "very light tint" look that defines this
            // preset.
            adaptive_dim: if dark { 0.12 } else { 0.04 },
            adaptive_boost: 0.05,
            keep_backdrop_alpha: false,
        }
    }

    /// The material for a dropdown/menu panel (`primitives::pick_list`'s
    /// popover menu, `components::menu_button`'s panel). Menus
    /// draw through this shader **directly**, the same way
    /// [`Self::modal_scrim`] does, never through
    /// `primitives::glass_panel`/`components::glass_item`'s
    /// compositor-upgrade path — see `components::menu_button`'s module doc
    /// for why (hyprglass has no per-item shape override yet, so every
    /// compositor glass item renders as a capsule at `min(w,h)/2` of its own
    /// box regardless of `corner_radius` below, wrong for a rectangular
    /// row-list panel; and its `item-clear` preset is tuned for a small
    /// decorative pill, not text-heavy rows that must stay legible).
    ///
    /// Distinct from `clear`/`hyprglass_window`/`hyprglass_ui` (all designed
    /// to show a clearly *lensed* edge over whatever sits behind a small
    /// pill) and from [`Self::modal_scrim`] (a full-window backdrop with no
    /// visible edge at all): a menu is a small, edge-visible panel like
    /// `clear`'s targets, but — like the scrim — it has a hard legibility
    /// floor to clear (real body text, over *arbitrary* busy page content),
    /// which `clear`'s very light tint was never asked to guarantee.
    /// `refraction_strength`/`lens_distortion`/`fresnel_strength`/
    /// `specular_strength` are all far below `clear`'s: a menu's edge is
    /// rarely looked at directly the way a floating pill's is, and a strong
    /// lens this close to a panel's own row text would distort it.
    /// `blur_strength`/`blur_iterations` are the second-heaviest in this
    /// file (after `modal_scrim`'s, which has to obscure an entire page):
    /// enough to wash out hard edges/text in whatever sits behind the panel
    /// before `tint_alpha` has to do the rest of the legibility work alone.
    /// `tint_color` reuses the exact neutral (`internal::colors::glass_tint`)
    /// `primitives::input_style`'s `Thick`-tier fill already uses, so a menu
    /// panel reads as the same "surface" family as every other near-opaque
    /// panel in this crate — just with real glass still underneath it.
    ///
    /// [`MenuMaterial`] picks the tint strength (see that type's own doc):
    /// `Regular` ("regular frost")
    /// sets `tint_alpha` to exactly the same value `SurfaceLevel::Thick`'s
    /// own opaque floor resolves to (`0.94` dark / `0.95` light, see
    /// `internal::materials::SurfaceLevel::opaque_floor`) — frosted enough
    /// to still read as glass, opaque enough to stay legible; `Thick`
    /// ("thick frost") pushes further, to `0.97` in both modes (`increase_
    /// contrast`'s own ceiling), for a near-opaque panel when even `Regular`
    /// isn't legible enough over a given backdrop. Neither is
    /// verified against a live contrast-ratio measurement — the values are
    /// chosen to land at or above `Thick`'s own AA-audited floor by
    /// construction, the same reasoning `tooltip`'s doc gives for reusing
    /// `Thick`, not an independently re-derived number the way `contrast::
    /// audit_theme`'s opaque-floor table is.
    pub fn menu(dark: bool, material: MenuMaterial) -> Self {
        let tint = crate::internal::colors::glass_tint(dark);
        let tint_alpha = match (material, dark) {
            (MenuMaterial::Regular, true) => 0.94,
            (MenuMaterial::Regular, false) => 0.95,
            (MenuMaterial::Thick, _) => 0.97,
        };

        Self {
            corner_radius: 12.0,
            rounding_power: 2.0,
            edge_thickness: 0.08,

            blur_strength: 2.0,
            blur_iterations: 3,

            refraction_strength: 0.2,
            refraction_flow: 0.0,
            refraction_spread: 0.3,
            chromatic_aberration: 0.0,
            lens_distortion: 0.1,

            fresnel_strength: 0.15,
            fresnel_tint: 0.0,
            fresnel_color: [1.0, 1.0, 1.0],
            fresnel_color_alpha: 0.0,

            specular_strength: 0.3,
            specular_angle: -45.0,

            bevel_strength: 0.2,
            bevel_size: 2.0,
            bevel_tint: 0.0,
            bevel_color: [1.0, 1.0, 1.0],
            bevel_color_alpha: 0.0,
            bevel_angle: -45.0,
            bevel_shadow: 0.1,

            glass_opacity: 1.0,
            tint_color: [tint.r, tint.g, tint.b],
            tint_alpha,

            brightness: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            vibrancy: 0.0,
            vibrancy_darkness: 0.0,
            adaptive_dim: if dark { 0.1 } else { 0.04 },
            adaptive_boost: 0.05,
            keep_backdrop_alpha: false,
        }
    }

    /// The material for a modal dialog panel (`components::feedback::
    /// dialog_panel`, and through it `dialog`/`confirmation_dialog`/
    /// `confirmation_dialog_panel`). The look is hyprglass's fallback for a
    /// compositor item, which is the owner's own `item-clear` preset, strong
    /// lens and dispersion included. In this shader's units that is [`Self::clear`]
    /// with the plugin's `blur_strength` 0.5 (the in-app `clear` look ports
    /// the plugin's 0.375; see [`Self::from_material`] for the 12/9 scale).
    /// `clear`'s refraction was narrowed for small items, so this
    /// pins back the live preset's own strength 3.5 and spread 0.55. The dialogs this crate
    /// draws take `theme.glass(Role::Dialog)` instead, the `small` slot's look.
    pub fn dialog(dark: bool) -> Self {
        Self {
            corner_radius: 16.0,
            blur_strength: 0.5 * (12.0 / 9.0),
            refraction_strength: 3.5,
            refraction_spread: 0.55,
            ..Self::clear(dark)
        }
    }

    /// Full-window modal scrim (`components::modal_overlay`). Shares
    /// [`Self::dialog`]'s look: the compositor fallback lens across the
    /// whole window, not a plain dim.
    pub fn modal_scrim(dark: bool) -> Self {
        Self {
            corner_radius: 0.0,
            ..Self::dialog(dark)
        }
    }
}

impl Default for GlassPreset {
    /// `clear(false)` — the Apple-like "Clear" look is the preferred default
    /// for `glass_panel`/`glass_pill` callers that don't pick a preset
    /// explicitly (every real call site in this crate passes its own
    /// preset, so this only matters for a future caller that relies on
    /// `GlassPreset::default()`/`..Default::default()`).
    /// `dark`'s effect on `clear()` is minor (tint_alpha/brightness/
    /// adaptive_dim only) — `false` is picked the same way
    /// `GlassIntensity::default()` picks one fixed `Regular` for both
    /// modes rather than branching on theme here; a caller that already
    /// has `theme.is_dark()` in scope should still call `clear(dark)`
    /// directly instead of relying on this.
    fn default() -> Self {
        Self::clear(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glass::{menu_material, resolve_look, LooksConfig, Role, Slot};
    use crate::tokens::glass::MenuMaterial;

    /// Non-color fields must match a hand-written constructor to `1e-5`.
    /// Color-derived fields (an 8-bit `0xRRGGBBAA` channel, matching the
    /// plugin's own format exactly — see [`GlassPreset::from_material`]'s
    /// doc) can only ever round-trip to the nearest `1/255` step: measured
    /// against the built-in looks and menu materials and every hand-written
    /// constructor below, the error tops out at ~0.0016 for every one of
    /// these presets, comfortably inside this tolerance — using it here says
    /// plainly that an 8-bit channel doesn't have more precision than that,
    /// rather than silently padding `1e-5` to make the assertion pass.
    const EPS: f32 = 1e-5;
    const COLOR_EPS: f32 = 1.0 / 255.0;

    /// Asserts every field of `actual` (built via [`GlassPreset::from_material`])
    /// matches `expected` (the hand-written constructor) — every field
    /// except `corner_radius`/`rounding_power`, which `from_material` never
    /// claims to reproduce (see that fn's own doc: no plugin counterpart,
    /// always caller-overridden via `with_corner_radius`).
    fn assert_parity(actual: GlassPreset, expected: GlassPreset, label: &str) {
        macro_rules! close {
            ($field:ident, $eps:expr) => {
                assert!(
                    (actual.$field - expected.$field).abs() <= $eps,
                    "{label}.{}: {:?} vs {:?} (want within {})",
                    stringify!($field),
                    actual.$field,
                    expected.$field,
                    $eps
                );
            };
        }
        macro_rules! close3 {
            ($field:ident, $eps:expr) => {
                for i in 0..3 {
                    assert!(
                        (actual.$field[i] - expected.$field[i]).abs() <= $eps,
                        "{label}.{}[{i}]: {:?} vs {:?} (want within {})",
                        stringify!($field),
                        actual.$field[i],
                        expected.$field[i],
                        $eps
                    );
                }
            };
        }

        assert_eq!(
            actual.blur_iterations, expected.blur_iterations,
            "{label}.blur_iterations"
        );
        close!(edge_thickness, EPS);
        close!(blur_strength, EPS);
        close!(refraction_strength, EPS);
        close!(refraction_flow, EPS);
        close!(refraction_spread, EPS);
        close!(chromatic_aberration, EPS);
        close!(lens_distortion, EPS);
        close!(fresnel_strength, EPS);
        close!(fresnel_tint, EPS);
        close3!(fresnel_color, COLOR_EPS);
        close!(fresnel_color_alpha, COLOR_EPS);
        close!(specular_strength, EPS);
        close!(specular_angle, EPS);
        close!(bevel_strength, EPS);
        close!(bevel_size, EPS);
        close!(bevel_tint, EPS);
        close3!(bevel_color, COLOR_EPS);
        close!(bevel_color_alpha, COLOR_EPS);
        close!(bevel_angle, EPS);
        close!(bevel_shadow, EPS);
        close!(glass_opacity, EPS);
        close3!(tint_color, COLOR_EPS);
        close!(tint_alpha, COLOR_EPS);
        close!(brightness, EPS);
        close!(contrast, EPS);
        close!(saturation, EPS);
        close!(vibrancy, EPS);
        close!(vibrancy_darkness, EPS);
        close!(adaptive_dim, EPS);
        close!(adaptive_boost, EPS);
    }

    /// Parity test: for an empty glass section, `GlassPreset::from_material` of the `small`
    /// slot's look and of the fixed menu material reproduce, field by field, the hand-written
    /// `clear` and `menu` constructors. If a `looks.json` value doesn't round-trip within this
    /// test's tolerance, the fix is in `looks.json`, never in this test.
    #[test]
    fn from_material_matches_the_constructors_for_an_empty_glass_section() {
        let config = LooksConfig::default();
        for dark in [true, false] {
            assert_parity(
                GlassPreset::from_material(&resolve_look(
                    &config,
                    Slot::Small,
                    Some("any-app"),
                    None,
                    dark,
                )),
                GlassPreset::clear(dark),
                "small",
            );
            assert_parity(
                GlassPreset::from_material(&menu_material(dark)),
                GlassPreset::menu(dark, MenuMaterial::Regular),
                "menu",
            );
        }
    }

    /// The thick menu is no role: it is what `crate::theme::HyprnuxTheme::glass` draws the menu
    /// role with under [`MenuMaterial::Thick`], taken here from the theme itself.
    #[test]
    fn the_theme_thick_menu_matches_the_hand_written_one() {
        let mut theme = crate::theme::HyprnuxTheme::new(true);
        theme.set_menu_material(MenuMaterial::Thick);
        for dark in [true, false] {
            theme.set_dark(dark);
            assert_parity(
                theme.glass(Role::Menu),
                GlassPreset::menu(dark, MenuMaterial::Thick),
                "menu-thick",
            );
        }
    }

    /// The modal look: the dialog is the `clear`
    /// item glass at the plugin's blur 0.5, the scrim is the same glass
    /// across the whole window (no corner radius).
    #[test]
    fn dialog_and_scrim_are_the_frozen_item_glass() {
        for dark in [true, false] {
            let dialog = GlassPreset::dialog(dark);
            let clear = GlassPreset::clear(dark);
            assert_eq!(dialog.blur_strength, 0.5 * (12.0 / 9.0));
            assert_eq!(dialog.refraction_strength, 3.5);
            assert_eq!(dialog.refraction_spread, 0.55);
            assert_eq!(dialog.chromatic_aberration, clear.chromatic_aberration);
            assert_eq!(dialog.tint_alpha, clear.tint_alpha);

            let scrim = GlassPreset::modal_scrim(dark);
            assert_eq!(scrim.corner_radius, 0.0);
            assert_eq!(scrim.blur_strength, dialog.blur_strength);
            assert_eq!(scrim.lens_distortion, dialog.lens_distortion);
        }
    }

    /// Keeping the backdrop's alpha is opt-in: off in every built-in preset, the default, and
    /// whatever `from_material` builds, the fixed dialog material included.
    #[test]
    fn keep_backdrop_alpha_is_off_unless_asked() {
        assert!(!GlassPreset::default().keep_backdrop_alpha);
        for dark in [true, false] {
            for preset in [
                GlassPreset::hyprglass_window(dark),
                GlassPreset::hyprglass_ui(),
                GlassPreset::clear(dark),
                GlassPreset::menu(dark, MenuMaterial::Regular),
                GlassPreset::menu(dark, MenuMaterial::Thick),
                GlassPreset::dialog(dark),
                GlassPreset::modal_scrim(dark),
                GlassPreset::from_material(&menu_material(dark)),
                GlassPreset::from_material(&crate::glass::dialog_material(None, dark)),
                GlassPreset::from_material(&resolve_look(
                    &LooksConfig::default(),
                    Slot::Small,
                    None,
                    None,
                    dark,
                )),
            ] {
                assert!(!preset.keep_backdrop_alpha, "{preset:?}");
                let kept = preset.with_keep_backdrop_alpha(true);
                assert!(kept.keep_backdrop_alpha);
                assert_eq!(kept.with_keep_backdrop_alpha(false), preset);
            }
        }
    }

    /// `with_corner_radius` (every `*_panel` caller's convention) must still
    /// override `dialog`'s own default, the same as every other preset.
    #[test]
    fn dialog_corner_radius_is_overridable() {
        let dialog = GlassPreset::dialog(false).with_corner_radius(24.0);
        assert_eq!(dialog.corner_radius, 24.0);
    }

    /// The edge lens, focus light and frost fields belong to the compositor alone: whatever
    /// they hold, every built-in look, the menu and the dialog give the same in-app preset.
    #[test]
    fn from_material_ignores_the_compositor_only_fields() {
        let mut materials = vec![menu_material(true), menu_material(false)];
        for dark in [true, false] {
            materials.push(crate::glass::dialog_material(None, dark));
            for name in crate::glass::builtin_look_names() {
                let config = LooksConfig::from_json(&serde_json::json!({ "default": name }));
                materials.push(resolve_look(&config, Slot::Apps, None, None, dark));
            }
        }
        for flat in materials {
            let expected = GlassPreset::from_material(&flat);
            for (px, height, reflection, light, color, frost, frost_blur) in [
                (0.0, 0.0, 0.0, 0.0, 0xffff_ff00, 0.0, 3.0),
                (18.0, 24.0, 0.4, 0.6, 0xffd0_8040, 0.5, 4.5),
                (900.0, 500.0, 1.0, 1.0, 0x0000_00ff, 1.0, 10.0),
            ] {
                let changed = crate::glass::FlatMaterial {
                    edge_thickness_px: px,
                    edge_height: height,
                    fresnel_reflection: reflection,
                    focus_light: light,
                    focus_light_color: color,
                    frost,
                    frost_blur,
                    ..flat
                };
                assert_eq!(GlassPreset::from_material(&changed), expected);
            }
        }
    }
}
