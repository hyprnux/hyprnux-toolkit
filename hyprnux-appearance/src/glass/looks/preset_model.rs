//! The preset model's `"glass"` section, read only to migrate it ([`super::migrate_glass_json`]):
//! the built-in presets and materials of the embedded `builtins.json`, a section's `preset`,
//! `apps`, `layers`, `presets` and `materials`, and the resolved window material of a preset.
//!
//! A preset names a material for each role it sets (`roles`), and an optional parent preset
//! (`inherits`) for the roles it leaves out. A user preset or material whose name matches a
//! built-in one overrides it field by field, never wholesale.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

use super::super::flat::{fill_defaults, finalize, flatten_material, prune_nulls, FlatMaterial};
use super::super::material::{Material, Role};

/// The built-in materials and presets of the preset model. The shell keeps its own verbatim
/// copy of this file, refreshed when its design tokens are synced.
pub(crate) const EMBEDDED_BUILTINS: &str = include_str!("../builtins.json");

/// One preset: a material name per role it sets, a label and description for a picker, and an
/// optional parent preset for the roles it leaves out. An unknown role key, a role value that
/// is not a string, or a label, description or `inherits` that is not a string fails the whole
/// entry.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Preset {
    pub(super) label: String,
    #[serde(default)]
    pub(super) description: String,
    pub(super) inherits: Option<String>,
    #[serde(default)]
    pub(super) roles: HashMap<Role, String>,
}

struct Builtins {
    materials: HashMap<String, Material>,
    presets: HashMap<String, Preset>,
}

fn builtins() -> &'static Builtins {
    static BUILTINS: OnceLock<Builtins> = OnceLock::new();
    BUILTINS.get_or_init(|| {
        let raw: Value = serde_json::from_str(EMBEDDED_BUILTINS)
            .expect("embedded glass/builtins.json must be valid JSON");
        let materials = raw
            .get("materials")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(name, value)| (name.clone(), Material::from_json(value)))
                    .collect()
            })
            .unwrap_or_default();
        let presets = raw
            .get("presets")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(name, value)| {
                        match serde_json::from_value::<Preset>(value.clone()) {
                            Ok(preset) => Some((name.clone(), preset)),
                            Err(err) => {
                                eprintln!(
                                    "hyprnux-ui: embedded glass builtin preset '{name}' failed to parse ({err}); dropping it"
                                );
                                None
                            }
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Builtins { materials, presets }
    })
}

/// Whether `name` is one of the built-in presets.
pub(super) fn is_builtin_preset(name: &str) -> bool {
    builtins().presets.contains_key(name)
}

/// A preset-model `"glass"` section, as [`Self::from_json`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PresetSection {
    /// The desktop preset name, `"hyprnux"` when absent or not a string.
    pub(super) preset: String,
    /// App id to preset name.
    pub(super) apps: HashMap<String, String>,
    /// Full layer namespace to preset name.
    pub(super) layers: HashMap<String, String>,
    /// The user's presets by name.
    pub(super) presets: HashMap<String, Preset>,
    /// The user's materials by name.
    pub(super) materials: HashMap<String, Material>,
}

impl Default for PresetSection {
    fn default() -> Self {
        PresetSection {
            preset: "hyprnux".to_string(),
            apps: HashMap::new(),
            layers: HashMap::new(),
            presets: HashMap::new(),
            materials: HashMap::new(),
        }
    }
}

impl PresetSection {
    /// Reads a section tolerantly. A `null` at any depth is an absent key ([`prune_nulls`]
    /// first); anything but an object is the default section. A `preset` that is not a string
    /// is ignored; an `apps` or `layers` entry that is not a string and a `presets` entry that
    /// does not parse are dropped with a warning on stderr, never their siblings.
    /// [`Material::from_json`] reads each `materials` entry, dropping a bad field on its own.
    pub(super) fn from_json(value: &Value) -> Self {
        let value = prune_nulls(value);
        let mut section = PresetSection::default();
        let Some(map) = value.as_object() else {
            return section;
        };

        if let Some(name) = map.get("preset").and_then(Value::as_str) {
            section.preset = name.to_string();
        }

        if let Some(apps) = map.get("apps").and_then(Value::as_object) {
            for (app_id, value) in apps {
                if let Some(name) = value.as_str() {
                    section.apps.insert(app_id.clone(), name.to_string());
                } else {
                    eprintln!(
                        "hyprnux-ui: glass.apps.{app_id} failed to parse (not a string); ignoring it"
                    );
                }
            }
        }

        if let Some(layers) = map.get("layers").and_then(Value::as_object) {
            for (namespace, value) in layers {
                if let Some(name) = value.as_str() {
                    section.layers.insert(namespace.clone(), name.to_string());
                } else {
                    eprintln!(
                        "hyprnux-ui: glass.layers.{namespace} failed to parse (not a string); ignoring it"
                    );
                }
            }
        }

        if let Some(presets) = map.get("presets").and_then(Value::as_object) {
            for (name, value) in presets {
                match serde_json::from_value::<Preset>(value.clone()) {
                    Ok(preset) => {
                        section.presets.insert(name.clone(), preset);
                    }
                    Err(err) => eprintln!(
                        "hyprnux-ui: glass.presets.{name} failed to parse ({err}); ignoring it"
                    ),
                }
            }
        }

        if let Some(materials) = map.get("materials").and_then(Value::as_object) {
            for (name, value) in materials {
                section
                    .materials
                    .insert(name.clone(), Material::from_json(value));
            }
        }

        section
    }

    /// The window material of preset `name` (a user or built-in preset; any other name reads as
    /// `"hyprnux"`), fully resolved in the dark or light theme: the material name found by
    /// [`role_material_name`] over the built-in presets with the user's laid over them, then
    /// that material in the built-in materials with the user's laid over them, its `inherits`
    /// chain flattened, the theme's part over the shared one, every unset field at the plugin's
    /// default. A material name that is no material resolves to the plugin's defaults alone.
    pub(super) fn window_material(&self, name: &str, dark: bool) -> FlatMaterial {
        let all = builtins();
        let presets = merge_presets(&all.presets, &self.presets);
        let preset = if presets.contains_key(name) {
            name
        } else {
            "hyprnux"
        };
        let material = role_material_name(&presets, preset, Role::Window);
        let materials = merge_materials(&all.materials, &self.materials);
        let (shared, dark_fields, light_fields) = flatten_material(&materials, &material);
        let variant = if dark { dark_fields } else { light_fields };
        finalize(fill_defaults(variant.overlay(shared), dark))
    }
}

/// Lays `user` presets over `base` (the built-ins): a name matching an existing preset
/// overrides it field by field (`roles` key by key; an empty `label` or `description` or an
/// unset `inherits` keeps the base's value); a new name is inserted as it is.
fn merge_presets(
    base: &HashMap<String, Preset>,
    user: &HashMap<String, Preset>,
) -> HashMap<String, Preset> {
    let mut merged = base.clone();
    for (name, over) in user {
        match merged.get_mut(name) {
            Some(existing) => {
                if !over.label.is_empty() {
                    existing.label = over.label.clone();
                }
                if !over.description.is_empty() {
                    existing.description = over.description.clone();
                }
                if over.inherits.is_some() {
                    existing.inherits = over.inherits.clone();
                }
                for (role, material) in &over.roles {
                    existing.roles.insert(*role, material.clone());
                }
            }
            None => {
                merged.insert(name.clone(), over.clone());
            }
        }
    }
    merged
}

/// Lays `user` materials over `base` field by field, each of the shared, `dark` and `light`
/// parts over its own, `inherits` when set; a new name is inserted as it is.
fn merge_materials(
    base: &HashMap<String, Material>,
    user: &HashMap<String, Material>,
) -> HashMap<String, Material> {
    let mut merged = base.clone();
    for (name, over) in user {
        match merged.get_mut(name) {
            Some(existing) => {
                existing.shared = over.shared.overlay(existing.shared);
                existing.dark = over.dark.overlay(existing.dark);
                existing.light = over.light.overlay(existing.light);
                if over.inherits.is_some() {
                    existing.inherits = over.inherits.clone();
                }
            }
            None => {
                merged.insert(name.clone(), over.clone());
            }
        }
    }
    merged
}

/// The material name preset `preset_name` gives `role`: its own `roles[role]`, else the first
/// one up its `inherits` chain, stopping at a repeat or an unknown preset; else the `hyprnux`
/// preset's, else the role's own name.
fn role_material_name(presets: &HashMap<String, Preset>, preset_name: &str, role: Role) -> String {
    let mut visited = HashSet::new();
    let mut current = preset_name.to_string();
    loop {
        if !visited.insert(current.clone()) {
            break;
        }
        let Some(preset) = presets.get(&current) else {
            break;
        };
        if let Some(material) = preset.roles.get(&role) {
            return material.clone();
        }
        match &preset.inherits {
            Some(parent) => current = parent.clone(),
            None => break,
        }
    }
    presets
        .get("hyprnux")
        .and_then(|hyprnux| hyprnux.roles.get(&role))
        .cloned()
        .unwrap_or_else(|| role.as_str().to_string())
}

/// The material the built-in `hyprnux` preset gives `role`, from the built-in materials alone:
/// its `inherits` chain flattened, the shared, `dark` and `light` parts apart, nothing filled
/// (`inherits` is `None`). What the shell's glass.lua keeps for the role on a slot's unedited
/// Hyprnux look ([`super::default_role_material`]).
pub(super) fn hyprnux_role_material(role: Role) -> Material {
    let all = builtins();
    let name = role_material_name(&all.presets, "hyprnux", role);
    let (shared, dark, light) = flatten_material(&all.materials, &name);
    Material {
        shared,
        inherits: None,
        dark,
        light,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::super::material::MaterialFields;
    use super::*;

    /// Built-in material `name` alone, fully resolved in one theme.
    fn builtin_material(name: &str, dark: bool) -> FlatMaterial {
        let (shared, dark_fields, light_fields) = flatten_material(&builtins().materials, name);
        let variant = if dark { dark_fields } else { light_fields };
        finalize(fill_defaults(variant.overlay(shared), dark))
    }

    #[test]
    fn preset_deserializes_from_json() {
        let preset: Preset = serde_json::from_value(json!({
            "label": "Frosted",
            "description": "Stronger blur and tint everywhere",
            "roles": {"window": "window-frosted", "menu": "menu-frosted"},
        }))
        .unwrap();
        assert_eq!(preset.label, "Frosted");
        assert_eq!(
            preset.roles.get(&Role::Window).map(String::as_str),
            Some("window-frosted")
        );
        assert_eq!(preset.inherits, None);
    }

    #[test]
    fn preset_tolerates_missing_keys() {
        let preset: Preset = serde_json::from_value(json!({"label": "Minimal"})).unwrap();
        assert_eq!(preset.label, "Minimal");
        assert_eq!(preset.description, "");
        assert!(preset.roles.is_empty());
    }

    /// No built-in material lets a window's glass show its own content, in either theme.
    #[test]
    fn no_builtin_material_samples_its_own_content() {
        assert!(!builtins().materials.is_empty());
        for name in builtins().materials.keys() {
            for dark in [true, false] {
                let flat = builtin_material(name, dark);
                assert_eq!(flat.self_sample, 0.0, "{name} (dark: {dark})");
            }
        }
    }

    #[test]
    fn no_builtin_material_has_grain_or_xray() {
        for name in builtins().materials.keys() {
            for dark in [true, false] {
                let flat = builtin_material(name, dark);
                assert_eq!(flat.noise_strength, 0.0, "{name} (dark: {dark})");
                assert!(!flat.xray, "{name} (dark: {dark})");
            }
        }
    }

    /// No built-in material sets the edge lens, focus light or frost: each keeps the plugin's
    /// default, in both themes.
    #[test]
    fn no_builtin_material_sets_edge_lens_focus_light_or_frost() {
        for name in builtins().materials.keys() {
            for dark in [true, false] {
                let flat = builtin_material(name, dark);
                let what = format!("{name} (dark: {dark})");
                assert_eq!(flat.edge_thickness_px, 0.0, "{what}");
                assert_eq!(flat.edge_height, 0.0, "{what}");
                assert_eq!(flat.fresnel_reflection, 0.0, "{what}");
                assert_eq!(flat.focus_light, 0.0, "{what}");
                assert_eq!(flat.focus_light_color, 0xffff_ff00, "{what}");
                assert_eq!(flat.frost, 0.0, "{what}");
                assert_eq!(flat.frost_blur, 3.0, "{what}");
            }
        }
    }

    #[test]
    fn default_section_is_hyprnux_and_empty() {
        let section = PresetSection::default();
        assert_eq!(section.preset, "hyprnux");
        assert!(section.apps.is_empty());
        assert!(section.layers.is_empty());
        assert!(section.presets.is_empty());
        assert!(section.materials.is_empty());
    }

    #[test]
    fn from_json_tolerates_missing_and_malformed_sections() {
        assert_eq!(
            PresetSection::from_json(&Value::Null),
            PresetSection::default()
        );
        assert_eq!(
            PresetSection::from_json(&json!({"preset": 42})),
            PresetSection::default()
        );
    }

    /// A bad entry in `apps`, `layers` or `presets` is dropped without its siblings or `preset`.
    #[test]
    fn from_json_drops_only_the_bad_entry() {
        let section = PresetSection::from_json(&json!({
            "preset": "frosted",
            "apps": {"good-app": "clear", "bad-app": 42},
            "layers": {"quickshell:bar": "clear", "quickshell:dock": 42},
            "presets": {"good-preset": {"label": "Good"}, "bad-preset": {"label": 42}},
        }));
        assert_eq!(section.preset, "frosted");
        assert_eq!(
            section.apps.get("good-app").map(String::as_str),
            Some("clear")
        );
        assert!(!section.apps.contains_key("bad-app"));
        assert_eq!(
            section.layers.get("quickshell:bar").map(String::as_str),
            Some("clear")
        );
        assert!(!section.layers.contains_key("quickshell:dock"));
        assert!(section.presets.contains_key("good-preset"));
        assert!(!section.presets.contains_key("bad-preset"));
    }

    /// `preset: null` is the key being absent: the section keeps `"hyprnux"`.
    #[test]
    fn null_preset_falls_back_to_hyprnux() {
        let section = PresetSection::from_json(&json!({"preset": null}));
        assert_eq!(section.preset, "hyprnux");
    }

    #[test]
    fn null_app_entry_is_absent() {
        let section = PresetSection::from_json(&json!({
            "apps": {"good-app": "clear", "tombstoned-app": null},
        }));
        assert_eq!(
            section.apps.get("good-app").map(String::as_str),
            Some("clear")
        );
        assert!(!section.apps.contains_key("tombstoned-app"));
    }

    #[test]
    fn null_preset_entry_is_absent() {
        let section = PresetSection::from_json(&json!({
            "presets": {"good-preset": {"label": "Good"}, "tombstoned-preset": null},
        }));
        assert!(section.presets.contains_key("good-preset"));
        assert!(!section.presets.contains_key("tombstoned-preset"));
    }

    /// `materials.<name>: null` leaves no entry, not an empty material under that name.
    #[test]
    fn null_material_entry_is_absent_not_an_empty_material() {
        let section = PresetSection::from_json(&json!({
            "materials": {"good-material": {"blur_strength": 1.0}, "tombstoned-material": null},
        }));
        assert!(section.materials.contains_key("good-material"));
        assert!(!section.materials.contains_key("tombstoned-material"));
    }

    /// `presets.<name>.roles.<role>: null` leaves that role unlisted, so it resolves through
    /// `inherits`, instead of failing the whole preset.
    #[test]
    fn null_role_in_a_preset_is_unlisted_not_a_parse_failure() {
        let section = PresetSection::from_json(&json!({
            "presets": {
                "custom": {
                    "label": "Custom",
                    "inherits": "hyprnux",
                    "roles": {"window": null, "panel": "my-panel"},
                },
            },
        }));
        let preset = section.presets.get("custom").expect("must still parse");
        assert!(!preset.roles.contains_key(&Role::Window));
        assert_eq!(
            preset.roles.get(&Role::Panel).map(String::as_str),
            Some("my-panel")
        );
        for dark in [true, false] {
            assert_eq!(
                section.window_material("custom", dark),
                section.window_material("hyprnux", dark)
            );
        }
    }

    /// A material field set to `null` is unset, exactly like the key being absent.
    #[test]
    fn null_material_field_is_unset() {
        let with_null = PresetSection::from_json(&json!({
            "materials": {"m": {"blur_strength": null, "contrast": 0.5}},
        }));
        let without_key = PresetSection::from_json(&json!({
            "materials": {"m": {"contrast": 0.5}},
        }));
        assert_eq!(
            with_null.materials["m"].shared.blur_strength,
            without_key.materials["m"].shared.blur_strength
        );
        assert_eq!(with_null.materials["m"].shared.blur_strength, None);
        assert_eq!(with_null.materials["m"].shared.contrast, Some(0.5));
    }

    #[test]
    fn every_shipped_preset_is_a_builtin() {
        for name in [
            "hyprnux",
            "frosted",
            "clear",
            "solid",
            "high_contrast",
            "subtle",
            "glass",
            "pomme",
            "clear_menus",
        ] {
            assert!(is_builtin_preset(name), "missing built-in preset {name}");
        }
        assert!(!is_builtin_preset("does-not-exist"));
    }

    #[test]
    fn the_hyprnux_preset_maps_every_role() {
        let preset = &builtins().presets["hyprnux"];
        for role in Role::ALL {
            assert!(
                preset.roles.contains_key(&role),
                "hyprnux preset must map every role, missing {role:?}"
            );
        }
    }

    #[test]
    fn the_hyprnux_window_keeps_its_dark_values() {
        let flat = PresetSection::default().window_material("hyprnux", true);
        assert_eq!(flat.blur_strength, 1.4);
        assert_eq!(flat.blur_iterations, 2);
        assert_eq!(flat.specular_angle, 0.0);
        assert_eq!(flat.bevel_angle, 315.0);
        assert_eq!(flat.brightness, 0.76);
        assert_eq!(flat.tint_color, 0x4a5b6f22);
    }

    #[test]
    fn an_unknown_preset_draws_the_hyprnux_window() {
        let section = PresetSection::default();
        for dark in [true, false] {
            assert_eq!(
                section.window_material("does-not-exist", dark),
                section.window_material("hyprnux", dark)
            );
        }
    }

    /// A preset whose `inherits` chain loops and names no window draws the hyprnux window.
    #[test]
    fn an_inherits_cycle_draws_the_hyprnux_window() {
        let section = PresetSection::from_json(&json!({
            "presets": {
                "a": {"label": "A", "inherits": "b"},
                "b": {"label": "B", "inherits": "a"},
            },
        }));
        for dark in [true, false] {
            assert_eq!(
                section.window_material("a", dark),
                section.window_material("hyprnux", dark)
            );
        }
    }

    /// A user material named like a built-in one overrides it field by field.
    #[test]
    fn a_user_material_overrides_the_builtin_window_field_by_field() {
        let section = PresetSection::from_json(&json!({
            "materials": {"window": {"blur_strength": 9.0}},
        }));
        let flat = section.window_material("hyprnux", true);
        assert_eq!(flat.blur_strength, 9.0);
        assert_eq!(flat.brightness, 0.76);
        assert_eq!(flat.tint_color, 0x4a5b6f22);
    }

    #[test]
    fn merge_materials_overrides_field_by_field() {
        let mut base = HashMap::new();
        base.insert(
            "window".to_string(),
            Material {
                shared: MaterialFields {
                    blur_strength: Some(1.4),
                    contrast: Some(1.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let mut user = HashMap::new();
        user.insert(
            "window".to_string(),
            Material {
                shared: MaterialFields {
                    blur_strength: Some(9.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let merged = merge_materials(&base, &user);
        let window = &merged["window"];
        assert_eq!(window.shared.blur_strength, Some(9.0));
        assert_eq!(window.shared.contrast, Some(1.0));
    }
}
