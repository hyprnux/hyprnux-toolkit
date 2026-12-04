//! [`migrate_glass_json`]: from the preset model (`preset`, `presets`, `materials`, roles) to
//! looks in slots. See [`super`]'s module doc for the rules.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::super::flat::{fill_defaults, finalize, FlatMaterial};
use super::super::material::{GlassColor, Material, MaterialFields};
use super::builtin_look;
use super::preset_model::{is_builtin_preset, PresetSection};

/// Keys of the looks model; a section with one of them (not `null`) is already migrated.
const LOOKS_KEYS: [&str; 3] = ["default", "slots", "looks"];
/// Keys only the preset model has.
const PRESET_KEYS: [&str; 3] = ["preset", "presets", "materials"];
/// Preset names that mean the default look of every slot.
const DEFAULT_PRESETS: [&str; 2] = ["hyprnux", "clear_menus"];
/// Fields a migrated look writes only when, in either theme, they differ from the plugin's
/// default: a preset that never set them gives a look that never names them.
const WRITTEN_WHEN_SET: [&str; 7] = [
    "edge_thickness_px",
    "edge_height",
    "fresnel_reflection",
    "focus_light",
    "focus_light_color",
    "frost",
    "frost_blur",
];

fn has_key(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(|value| !value.is_null())
}

fn has_looks_keys(map: &Map<String, Value>) -> bool {
    LOOKS_KEYS.iter().any(|key| has_key(map, key))
}

/// Whether a section is in the preset model: no `default`, `slots` nor `looks`, and at least one
/// of `preset`, `presets` or `materials` (`null` counting as absent).
pub(super) fn is_preset_shaped(map: &Map<String, Value>) -> bool {
    !has_looks_keys(map) && PRESET_KEYS.iter().any(|key| has_key(map, key))
}

/// Turns a preset-model `"glass"` section into a looks section, one way and without side
/// effects:
///
/// - `preset`: `"hyprnux"`, `"clear_menus"`, absent or unknown give no `default`; another
///   built-in preset or a user preset becomes `"default"`, naming the look of the same name.
///   `slots` is never written.
/// - Each user preset in `presets` becomes a look of the same name: its label and description
///   when not empty, and the preset's window material resolved through user and built-in
///   presets and materials, fully flattened, with `dark` and `light` overrides where the two
///   themes differ. A field the built-in look of that name sets per theme is always written per
///   theme, so the built-in never shows through. The edge lens, focus light and frost fields
///   are left out where both themes resolve them to the plugin's default. Float fields are
///   written as the shortest decimal of their `f32` value.
/// - `apps` and `layers` keep their entries, except those naming `"hyprnux"` or `"clear_menus"`
///   and those that are not strings; an empty map is left out.
/// - `materials` and `presets` go; `layerDefaults` and unknown keys are kept as they are.
///
/// A `null` at any depth of the preset keys is an absent key. A section that already has
/// `default`, `slots` or `looks` is returned as it is, and anything but an object gives an empty
/// object.
pub fn migrate_glass_json(old: &Value) -> Value {
    let Some(map) = old.as_object() else {
        return Value::Object(Map::new());
    };
    if has_looks_keys(map) {
        return old.clone();
    }
    let config = PresetSection::from_json(old);
    let consumed: HashSet<&str> = PRESET_KEYS
        .iter()
        .chain(&LOOKS_KEYS)
        .chain(&["apps", "layers"])
        .copied()
        .collect();
    let mut out: Map<String, Value> = map
        .iter()
        .filter(|(key, _)| !consumed.contains(key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    let desktop = config.preset.as_str();
    let known = is_builtin_preset(desktop) || config.presets.contains_key(desktop);
    if known && !DEFAULT_PRESETS.contains(&desktop) {
        out.insert("default".to_string(), Value::String(desktop.to_string()));
    }

    for (key, entries) in [("apps", &config.apps), ("layers", &config.layers)] {
        let kept: Map<String, Value> = entries
            .iter()
            .filter(|(_, name)| !DEFAULT_PRESETS.contains(&name.as_str()))
            .map(|(id, name)| (id.clone(), Value::String(name.clone())))
            .collect();
        if !kept.is_empty() {
            out.insert(key.to_string(), Value::Object(kept));
        }
    }

    let looks: Map<String, Value> = config
        .presets
        .iter()
        .map(|(name, preset)| {
            let mut look = Map::new();
            if !preset.label.is_empty() {
                look.insert("label".to_string(), Value::String(preset.label.clone()));
            }
            if !preset.description.is_empty() {
                let description = Value::String(preset.description.clone());
                look.insert("description".to_string(), description);
            }
            look.extend(window_look_fields(&config, name));
            (name.clone(), Value::Object(look))
        })
        .collect();
    if !looks.is_empty() {
        out.insert("looks".to_string(), Value::Object(looks));
    }
    Value::Object(out)
}

/// The material fields of the look migrated from preset `name`: its resolved window material in
/// both themes, shared where they agree, under `dark` and `light` where they differ or where
/// the built-in look of that name sets the field per theme. A field of [`WRITTEN_WHEN_SET`] at
/// the plugin's default in both themes is left out.
fn window_look_fields(config: &PresetSection, name: &str) -> Map<String, Value> {
    let dark = flat_json(&config.window_material(name, true));
    let light = flat_json(&config.window_material(name, false));

    let per_theme: HashSet<String> = builtin_look(name)
        .map(|look| {
            let mut keys = field_keys(look.material.dark);
            keys.extend(field_keys(look.material.light));
            keys
        })
        .unwrap_or_default();

    let defaults = flat_json(&finalize(fill_defaults(MaterialFields::default(), true)));

    let mut shared = Map::new();
    let mut dark_out = Map::new();
    let mut light_out = Map::new();
    for (key, dark_value) in dark {
        let light_value = light.get(&key).cloned().unwrap_or(Value::Null);
        let default = defaults.get(&key);
        if WRITTEN_WHEN_SET.contains(&key.as_str())
            && !per_theme.contains(&key)
            && default == Some(&dark_value)
            && default == Some(&light_value)
        {
            continue;
        }
        if dark_value == light_value && !per_theme.contains(&key) {
            shared.insert(key, dark_value);
        } else {
            dark_out.insert(key.clone(), dark_value);
            light_out.insert(key, light_value);
        }
    }
    if !dark_out.is_empty() {
        shared.insert("dark".to_string(), Value::Object(dark_out));
    }
    if !light_out.is_empty() {
        shared.insert("light".to_string(), Value::Object(light_out));
    }
    shared
}

/// The keys of the fields `fields` sets.
fn field_keys(fields: MaterialFields) -> HashSet<String> {
    let material = Material {
        shared: fields,
        ..Material::default()
    };
    match material.to_json() {
        Value::Object(map) => map.keys().cloned().collect(),
        _ => HashSet::new(),
    }
}

/// Every field of `flat` as material JSON, each float the shortest decimal of its `f32` value.
fn flat_json(flat: &FlatMaterial) -> Map<String, Value> {
    let material = Material {
        shared: fields_of(flat),
        ..Material::default()
    };
    match material.to_json() {
        Value::Object(map) => map
            .into_iter()
            .map(|(key, value)| (key, shortest_f32(value)))
            .collect(),
        _ => Map::new(),
    }
}

/// A float JSON number rewritten as the shortest decimal that reads back as the same `f32`
/// (`0.4000000059604645` becomes `0.4`); any other value is returned unchanged.
fn shortest_f32(value: Value) -> Value {
    match value.as_f64() {
        Some(number) if value.is_f64() => (number as f32)
            .to_string()
            .parse::<f64>()
            .map(Value::from)
            .unwrap_or(value),
        _ => value,
    }
}

/// Every field of `flat`, set.
fn fields_of(flat: &FlatMaterial) -> MaterialFields {
    MaterialFields {
        blur_strength: Some(flat.blur_strength),
        blur_iterations: Some(flat.blur_iterations),
        refraction_strength: Some(flat.refraction_strength),
        refraction_flow: Some(flat.refraction_flow),
        refraction_spread: Some(flat.refraction_spread),
        chromatic_aberration: Some(flat.chromatic_aberration),
        lens_distortion: Some(flat.lens_distortion),
        fresnel_strength: Some(flat.fresnel_strength),
        fresnel_tint: Some(flat.fresnel_tint),
        fresnel_color: Some(GlassColor(flat.fresnel_color)),
        specular_strength: Some(flat.specular_strength),
        specular_angle: Some(flat.specular_angle),
        bevel_strength: Some(flat.bevel_strength),
        bevel_size: Some(flat.bevel_size),
        bevel_tint: Some(flat.bevel_tint),
        bevel_color: Some(GlassColor(flat.bevel_color)),
        bevel_angle: Some(flat.bevel_angle),
        bevel_shadow: Some(flat.bevel_shadow),
        glass_opacity: Some(flat.glass_opacity),
        edge_thickness: Some(flat.edge_thickness),
        tint_color: Some(GlassColor(flat.tint_color)),
        brightness: Some(flat.brightness),
        contrast: Some(flat.contrast),
        saturation: Some(flat.saturation),
        vibrancy: Some(flat.vibrancy),
        vibrancy_darkness: Some(flat.vibrancy_darkness),
        adaptive_dim: Some(flat.adaptive_dim),
        adaptive_boost: Some(flat.adaptive_boost),
        self_sample: Some(flat.self_sample),
        noise_strength: Some(flat.noise_strength),
        xray: Some(flat.xray),
        edge_thickness_px: Some(flat.edge_thickness_px),
        edge_height: Some(flat.edge_height),
        fresnel_reflection: Some(flat.fresnel_reflection),
        focus_light: Some(flat.focus_light),
        focus_light_color: Some(GlassColor(flat.focus_light_color)),
        frost: Some(flat.frost),
        frost_blur: Some(flat.frost_blur),
    }
}
