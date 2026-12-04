//! [`FlatMaterial`], a material with every hyprglass field resolved, and the steps every
//! resolution to one shares: [`prune_nulls`] on the JSON read, [`flatten_material`] over an
//! `inherits` chain, [`fill_defaults`] from the plugin's own defaults, and [`finalize`].

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::material::{GlassColor, Material, MaterialFields};

/// Strips every `null`-valued entry out of a JSON object, recursively
/// through nested objects — a JSON array is left alone (its elements are
/// values at a position, not named entries that can be "absent", so this
/// never recurses into one). A `null` anywhere in the `glass` section means
/// "not set", the same tombstone convention `appearance::cascade` already
/// applies for the new-user tier one level up, and pruning it once, up
/// front, is what keeps every reader of that section (per-entry parsing,
/// [`Material`]'s own per-field tolerance) from having to special-case
/// `null` itself.
pub(super) fn prune_nulls(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), prune_nulls(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Flattens `name`'s `inherits` chain into three
/// independent [`MaterialFields`] chains (`shared`/`dark`/`light`), depth
/// ≤ 8, cycle-safe. Within each chain, a field set closer to `name` always
/// wins over the same field set further up the chain.
pub(super) fn flatten_material(
    materials: &HashMap<String, Material>,
    name: &str,
) -> (MaterialFields, MaterialFields, MaterialFields) {
    fn go(
        materials: &HashMap<String, Material>,
        name: &str,
        visited: &mut HashSet<String>,
        depth: u8,
    ) -> (MaterialFields, MaterialFields, MaterialFields) {
        const MAX_DEPTH: u8 = 8;
        if depth >= MAX_DEPTH || !visited.insert(name.to_string()) {
            return Default::default();
        }
        let Some(material) = materials.get(name) else {
            return Default::default();
        };
        let (parent_shared, parent_dark, parent_light) = match &material.inherits {
            Some(parent) => go(materials, parent, visited, depth + 1),
            None => Default::default(),
        };
        (
            material.shared.overlay(parent_shared),
            material.dark.overlay(parent_dark),
            material.light.overlay(parent_light),
        )
    }
    go(materials, name, &mut HashSet::new(), 0)
}

/// Per-theme hard-coded fallbacks for the fields that naturally differ
/// between dark/light even with nothing else set — mirrors
/// `BuiltInPresets.hpp`'s `DARK_THEME_DEFAULTS`/`LIGHT_THEME_DEFAULTS`
/// (lines 23-24).
struct ThemeDefaults {
    brightness: f32,
    contrast: f32,
    saturation: f32,
    vibrancy: f32,
    vibrancy_darkness: f32,
    adaptive_dim: f32,
    adaptive_boost: f32,
}

const DARK_THEME_DEFAULTS: ThemeDefaults = ThemeDefaults {
    brightness: 0.82,
    contrast: 0.90,
    saturation: 0.80,
    vibrancy: 0.15,
    vibrancy_darkness: 0.0,
    adaptive_dim: 0.4,
    adaptive_boost: 0.0,
};

const LIGHT_THEME_DEFAULTS: ThemeDefaults = ThemeDefaults {
    brightness: 1.12,
    contrast: 0.92,
    saturation: 0.85,
    vibrancy: 0.12,
    vibrancy_darkness: 0.0,
    adaptive_dim: 0.0,
    adaptive_boost: 0.4,
};

/// Every other field's plugin-global fallback — mirrors
/// `BuiltInPresets.hpp`'s `GlobalDefaults` namespace (lines 30-51).
mod global_defaults {
    pub const BLUR_STRENGTH: f32 = 2.0;
    pub const BLUR_ITERATIONS: u32 = 3;
    pub const REFRACTION_STRENGTH: f32 = 0.6;
    pub const CHROMATIC_ABERRATION: f32 = 0.5;
    pub const FRESNEL_STRENGTH: f32 = 0.6;
    pub const SPECULAR_STRENGTH: f32 = 0.8;
    pub const SPECULAR_ANGLE: f32 = 0.0;
    pub const GLASS_OPACITY: f32 = 1.0;
    pub const EDGE_THICKNESS: f32 = 0.06;
    pub const TINT_COLOR: u32 = 0x8899_aa22;
    pub const LENS_DISTORTION: f32 = 0.5;
    pub const REFRACTION_FLOW: f32 = 0.0;
    pub const REFRACTION_SPREAD: f32 = 1.0;
    pub const FRESNEL_TINT: f32 = 0.0;
    pub const BEVEL_STRENGTH: f32 = 0.0;
    pub const BEVEL_SIZE: f32 = 6.0;
    pub const FRESNEL_COLOR: u32 = 0xffff_ff00;
    pub const BEVEL_COLOR: u32 = 0xffff_ff00;
    pub const BEVEL_TINT: f32 = 0.0;
    pub const BEVEL_ANGLE: f32 = 315.0;
    pub const BEVEL_SHADOW: f32 = 0.0;
    pub const SELF_SAMPLE: f32 = 0.0;
    pub const NOISE_STRENGTH: f32 = 0.0;
    pub const XRAY: bool = false;
    pub const EDGE_THICKNESS_PX: f32 = 0.0;
    pub const EDGE_HEIGHT: f32 = 0.0;
    pub const FRESNEL_REFLECTION: f32 = 0.0;
    pub const FOCUS_LIGHT: f32 = 0.0;
    pub const FOCUS_LIGHT_COLOR: u32 = 0xffff_ff00;
    pub const FROST: f32 = 0.0;
    pub const FROST_BLUR: f32 = 3.0;
}

/// Upper bounds of the fields [`finalize`] clamps, the plugin's own.
mod limits {
    pub const EDGE_HEIGHT: f32 = 500.0;
    pub const FRESNEL_REFLECTION: f32 = 1.0;
    pub const FOCUS_LIGHT: f32 = 1.0;
    pub const FROST: f32 = 1.0;
    pub const FROST_BLUR: f32 = 10.0;
}

/// `value` capped at `max`, and `0` (off) for zero, a negative value or NaN, like the plugin.
fn off_or_capped(value: f32, max: f32) -> f32 {
    if value > 0.0 {
        value.min(max)
    } else {
        0.0
    }
}

/// `value` when finite and above zero, else `0` (off): a length with no fixed upper bound.
fn off_or_length(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Fills every still-unset field with the plugin's hard-coded defaults, so
/// the result is always fully populated.
pub(super) fn fill_defaults(fields: MaterialFields, dark: bool) -> MaterialFields {
    use global_defaults as g;
    let theme = if dark {
        &DARK_THEME_DEFAULTS
    } else {
        &LIGHT_THEME_DEFAULTS
    };
    MaterialFields {
        blur_strength: Some(fields.blur_strength.unwrap_or(g::BLUR_STRENGTH)),
        blur_iterations: Some(fields.blur_iterations.unwrap_or(g::BLUR_ITERATIONS)),
        refraction_strength: Some(fields.refraction_strength.unwrap_or(g::REFRACTION_STRENGTH)),
        refraction_flow: Some(fields.refraction_flow.unwrap_or(g::REFRACTION_FLOW)),
        refraction_spread: Some(fields.refraction_spread.unwrap_or(g::REFRACTION_SPREAD)),
        chromatic_aberration: Some(
            fields
                .chromatic_aberration
                .unwrap_or(g::CHROMATIC_ABERRATION),
        ),
        lens_distortion: Some(fields.lens_distortion.unwrap_or(g::LENS_DISTORTION)),
        fresnel_strength: Some(fields.fresnel_strength.unwrap_or(g::FRESNEL_STRENGTH)),
        fresnel_tint: Some(fields.fresnel_tint.unwrap_or(g::FRESNEL_TINT)),
        fresnel_color: Some(fields.fresnel_color.unwrap_or(GlassColor(g::FRESNEL_COLOR))),
        specular_strength: Some(fields.specular_strength.unwrap_or(g::SPECULAR_STRENGTH)),
        specular_angle: Some(fields.specular_angle.unwrap_or(g::SPECULAR_ANGLE)),
        bevel_strength: Some(fields.bevel_strength.unwrap_or(g::BEVEL_STRENGTH)),
        bevel_size: Some(fields.bevel_size.unwrap_or(g::BEVEL_SIZE)),
        bevel_tint: Some(fields.bevel_tint.unwrap_or(g::BEVEL_TINT)),
        bevel_color: Some(fields.bevel_color.unwrap_or(GlassColor(g::BEVEL_COLOR))),
        bevel_angle: Some(fields.bevel_angle.unwrap_or(g::BEVEL_ANGLE)),
        bevel_shadow: Some(fields.bevel_shadow.unwrap_or(g::BEVEL_SHADOW)),
        glass_opacity: Some(fields.glass_opacity.unwrap_or(g::GLASS_OPACITY)),
        edge_thickness: Some(fields.edge_thickness.unwrap_or(g::EDGE_THICKNESS)),
        tint_color: Some(fields.tint_color.unwrap_or(GlassColor(g::TINT_COLOR))),
        brightness: Some(fields.brightness.unwrap_or(theme.brightness)),
        contrast: Some(fields.contrast.unwrap_or(theme.contrast)),
        saturation: Some(fields.saturation.unwrap_or(theme.saturation)),
        vibrancy: Some(fields.vibrancy.unwrap_or(theme.vibrancy)),
        vibrancy_darkness: Some(fields.vibrancy_darkness.unwrap_or(theme.vibrancy_darkness)),
        adaptive_dim: Some(fields.adaptive_dim.unwrap_or(theme.adaptive_dim)),
        adaptive_boost: Some(fields.adaptive_boost.unwrap_or(theme.adaptive_boost)),
        self_sample: Some(fields.self_sample.unwrap_or(g::SELF_SAMPLE)),
        noise_strength: Some(fields.noise_strength.unwrap_or(g::NOISE_STRENGTH)),
        xray: Some(fields.xray.unwrap_or(g::XRAY)),
        edge_thickness_px: Some(fields.edge_thickness_px.unwrap_or(g::EDGE_THICKNESS_PX)),
        edge_height: Some(fields.edge_height.unwrap_or(g::EDGE_HEIGHT)),
        fresnel_reflection: Some(fields.fresnel_reflection.unwrap_or(g::FRESNEL_REFLECTION)),
        focus_light: Some(fields.focus_light.unwrap_or(g::FOCUS_LIGHT)),
        focus_light_color: Some(
            fields
                .focus_light_color
                .unwrap_or(GlassColor(g::FOCUS_LIGHT_COLOR)),
        ),
        frost: Some(fields.frost.unwrap_or(g::FROST)),
        frost_blur: Some(fields.frost_blur.unwrap_or(g::FROST_BLUR)),
    }
}

/// Normalizes an angle into `0.0..360.0` — the plugin has no negative
/// sentinel (`PluginConfig.hpp`'s `SENTINEL_FLOAT = -1.0`), so an in-app
/// negative angle (e.g. `GlassPreset::clear`'s `-45.0`) must be rewritten
/// before it can round-trip through a `hyprglass.preset(...)` call.
pub fn normalize_angle(degrees: f32) -> f32 {
    let m = degrees % 360.0;
    if m < 0.0 {
        m + 360.0
    } else {
        m
    }
}

/// Every hyprglass physics field, fully resolved — the output of every
/// glass resolution. Colors are packed `0xRRGGBBAA`, angles normalized to
/// `0..360` (see [`normalize_angle`]), and the edge lens, focus light and
/// frost fields clamped to the plugin's own ranges (see [`finalize`]).
///
/// `Deserialize` exists for the glass vector tests: parsing a vector's
/// `expected` object directly into this same `f32`/`u32` shape (rather than
/// a generic `serde_json::Value`, which would compare `f64`s) is what keeps
/// the comparison exact — both this struct's fields
/// and the vector's JSON literals go through the identical `f64 -> f32`
/// narrowing cast, so a value like `1.65` lands on the same bit pattern on
/// both sides instead of exposing double-vs-single-precision drift.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FlatMaterial {
    pub blur_strength: f32,
    pub blur_iterations: u32,
    pub refraction_strength: f32,
    pub refraction_flow: f32,
    pub refraction_spread: f32,
    pub chromatic_aberration: f32,
    pub lens_distortion: f32,
    pub fresnel_strength: f32,
    pub fresnel_tint: f32,
    pub fresnel_color: u32,
    pub specular_strength: f32,
    pub specular_angle: f32,
    pub bevel_strength: f32,
    pub bevel_size: f32,
    pub bevel_tint: f32,
    pub bevel_color: u32,
    pub bevel_angle: f32,
    pub bevel_shadow: f32,
    pub glass_opacity: f32,
    pub edge_thickness: f32,
    pub tint_color: u32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub vibrancy: f32,
    pub vibrancy_darkness: f32,
    pub adaptive_dim: f32,
    pub adaptive_boost: f32,
    pub self_sample: f32,
    pub noise_strength: f32,
    pub xray: bool,
    /// Logical pixels, `0` (off) or above, no fixed upper bound.
    pub edge_thickness_px: f32,
    /// Logical pixels, `0..=500`, `0` off.
    pub edge_height: f32,
    /// `0..=1`.
    pub fresnel_reflection: f32,
    /// `0..=1`, `0` off.
    pub focus_light: f32,
    pub focus_light_color: u32,
    /// `0..=1`, `0` off.
    pub frost: f32,
    /// `0..=10`, in `blur_strength` units.
    pub frost_blur: f32,
}

/// Every field of `fields` must already be `Some` (i.e. it went through
/// [`fill_defaults`]) — panics via `expect` otherwise, which would only
/// ever indicate a bug in this module, never bad input data.
///
/// Clamps the edge lens, focus light and frost fields as the plugin reads them: zero, a
/// negative value or NaN is off (`0`), and each is capped at its plugin maximum
/// (`edge_thickness_px` has none: the plugin caps it per surface when drawing). Every other
/// field passes through as set.
pub(super) fn finalize(fields: MaterialFields) -> FlatMaterial {
    let f = |v: Option<f32>| v.expect("fill_defaults must set every field before finalize");
    let u = |v: Option<u32>| v.expect("fill_defaults must set every field before finalize");
    let b = |v: Option<bool>| v.expect("fill_defaults must set every field before finalize");
    let c = |v: Option<GlassColor>| {
        v.expect("fill_defaults must set every field before finalize")
            .0
    };
    FlatMaterial {
        blur_strength: f(fields.blur_strength),
        blur_iterations: u(fields.blur_iterations),
        refraction_strength: f(fields.refraction_strength),
        refraction_flow: f(fields.refraction_flow),
        refraction_spread: f(fields.refraction_spread),
        chromatic_aberration: f(fields.chromatic_aberration),
        lens_distortion: f(fields.lens_distortion),
        fresnel_strength: f(fields.fresnel_strength),
        fresnel_tint: f(fields.fresnel_tint),
        fresnel_color: c(fields.fresnel_color),
        specular_strength: f(fields.specular_strength),
        specular_angle: normalize_angle(f(fields.specular_angle)),
        bevel_strength: f(fields.bevel_strength),
        bevel_size: f(fields.bevel_size),
        bevel_tint: f(fields.bevel_tint),
        bevel_color: c(fields.bevel_color),
        bevel_angle: normalize_angle(f(fields.bevel_angle)),
        bevel_shadow: f(fields.bevel_shadow),
        glass_opacity: f(fields.glass_opacity),
        edge_thickness: f(fields.edge_thickness),
        tint_color: c(fields.tint_color),
        brightness: f(fields.brightness),
        contrast: f(fields.contrast),
        saturation: f(fields.saturation),
        vibrancy: f(fields.vibrancy),
        vibrancy_darkness: f(fields.vibrancy_darkness),
        adaptive_dim: f(fields.adaptive_dim),
        adaptive_boost: f(fields.adaptive_boost),
        self_sample: f(fields.self_sample),
        noise_strength: f(fields.noise_strength),
        xray: b(fields.xray),
        edge_thickness_px: off_or_length(f(fields.edge_thickness_px)),
        edge_height: off_or_capped(f(fields.edge_height), limits::EDGE_HEIGHT),
        fresnel_reflection: off_or_capped(f(fields.fresnel_reflection), limits::FRESNEL_REFLECTION),
        focus_light: off_or_capped(f(fields.focus_light), limits::FOCUS_LIGHT),
        focus_light_color: c(fields.focus_light_color),
        frost: off_or_capped(f(fields.frost), limits::FROST),
        frost_blur: off_or_capped(f(fields.frost_blur), limits::FROST_BLUR),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_angle_wraps_negative_into_0_360() {
        assert_eq!(normalize_angle(-45.0), 315.0);
        assert_eq!(normalize_angle(0.0), 0.0);
        assert_eq!(normalize_angle(315.0), 315.0);
        assert_eq!(normalize_angle(-360.0), 0.0);
        assert_eq!(normalize_angle(360.0), 0.0);
        assert_eq!(normalize_angle(-720.0 - 45.0), 315.0);
    }

    #[test]
    fn flatten_material_is_cycle_safe() {
        let mut materials = HashMap::new();
        materials.insert(
            "a".to_string(),
            Material {
                inherits: Some("b".to_string()),
                ..Default::default()
            },
        );
        materials.insert(
            "b".to_string(),
            Material {
                inherits: Some("a".to_string()),
                ..Default::default()
            },
        );
        // Must terminate rather than looping forever.
        let (shared, _, _) = flatten_material(&materials, "a");
        assert_eq!(shared, MaterialFields::default());
    }

    #[test]
    fn flatten_material_resolves_a_real_inherits_chain() {
        let mut materials = HashMap::new();
        materials.insert(
            "ui".to_string(),
            Material {
                shared: MaterialFields {
                    blur_strength: Some(1.0),
                    contrast: Some(1.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        materials.insert(
            "ui-notification".to_string(),
            Material {
                inherits: Some("ui".to_string()),
                shared: MaterialFields {
                    blur_strength: Some(2.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let (shared, _, _) = flatten_material(&materials, "ui-notification");
        assert_eq!(shared.blur_strength, Some(2.0)); // child wins
        assert_eq!(shared.contrast, Some(1.0)); // inherited from parent
    }
}
