use serde::Deserialize;
use serde_json::{json, Value};

use super::preset_model::{is_builtin_preset, PresetSection};
use super::*;

/// The role each slot stands for in the preset model.
const SLOT_ROLES: [(Slot, &str); 3] = [
    (Slot::Apps, "window"),
    (Slot::Shell, "panel"),
    (Slot::Small, "item"),
];

/// The material the `hyprnux` preset of `builtins.json` names for `role`, resolved in one
/// theme.
fn hyprnux_role_material(role: &str, dark: bool) -> FlatMaterial {
    let builtins: Value =
        serde_json::from_str(include_str!("../builtins.json")).expect("builtins.json is JSON");
    let material = builtins["presets"]["hyprnux"]["roles"][role]
        .as_str()
        .expect("the hyprnux preset maps every role");
    let section = json!({ "presets": { "role": { "roles": { "window": material } } } });
    PresetSection::from_json(&section).window_material("role", dark)
}

/// The window material a preset-model `section` draws for `app`: its `apps` entry when it
/// names a known preset, else the section's `preset`.
fn preset_window(section: &PresetSection, app: &str, dark: bool) -> FlatMaterial {
    let known = |name: &&String| is_builtin_preset(name) || section.presets.contains_key(*name);
    let preset = section
        .apps
        .get(app)
        .filter(known)
        .unwrap_or(&section.preset);
    section.window_material(preset, dark)
}

#[test]
fn slot_names_round_trip() {
    for slot in Slot::ALL {
        assert_eq!(Slot::parse(slot.as_str()), Some(slot));
        assert_eq!(slot.to_string(), slot.as_str());
        let json = serde_json::to_value(slot).unwrap();
        assert_eq!(json, slot.as_str());
        assert_eq!(serde_json::from_value::<Slot>(json).unwrap(), slot);
    }
    assert_eq!(Slot::parse("menu"), None);
    assert_eq!(Slot::parse("Apps"), None);
}

#[test]
fn builtin_looks_list_slot_defaults_first_then_the_styles() {
    assert_eq!(
        builtin_look_names(),
        [
            "hyprnux-apps",
            "hyprnux-shell",
            "hyprnux-small",
            "frosted",
            "clear",
            "solid",
            "high_contrast",
            "subtle",
            "glass",
            "pomme",
            "hyprnux-terminal",
        ]
    );
    for name in builtin_look_names() {
        let look = builtin_look(name).expect("listed look exists");
        assert!(look.label.is_some(), "{name} has a label");
        assert_eq!(look.material.inherits, None, "{name} is flattened");
    }
    for slot in Slot::ALL {
        assert!(builtin_look(default_look_name(slot)).is_some());
    }
    assert!(builtin_look("menu").is_none(), "the menu is not a look");
    assert!(builtin_look("hyprnux").is_none());
}

/// Every slot of an empty section resolves exactly like the role it stands for in the
/// `hyprnux` preset, in both themes.
#[test]
fn empty_section_matches_the_hyprnux_preset_roles() {
    let looks = LooksConfig::default();
    for (slot, role) in SLOT_ROLES {
        for dark in [true, false] {
            assert_eq!(
                resolve_look(&looks, slot, None, None, dark),
                hyprnux_role_material(role, dark),
                "{slot} / {role} (dark: {dark})"
            );
        }
    }
}

/// The fixed menu is the `hyprnux` preset's menu role.
#[test]
fn menu_matches_the_hyprnux_preset_menu() {
    for dark in [true, false] {
        assert_eq!(
            menu_material(dark),
            hyprnux_role_material("menu", dark),
            "dark: {dark}"
        );
    }
}

/// Each alternative style is the window material of the built-in preset of the same name.
#[test]
fn styles_match_their_preset_window() {
    let styles: Vec<&str> = builtin_look_names()
        .into_iter()
        .filter(|name| !name.starts_with("hyprnux-"))
        .collect();
    assert_eq!(styles.len(), 7);
    for name in styles {
        assert!(is_builtin_preset(name), "{name} is a preset");
        let looks = LooksConfig::from_json(&json!({ "slots": { "small": name } }));
        for dark in [true, false] {
            assert_eq!(
                resolve_look(&looks, Slot::Small, None, None, dark),
                PresetSection::default().window_material(name, dark),
                "{name} (dark: {dark})"
            );
        }
    }
}

#[test]
fn empty_or_malformed_section_is_the_default() {
    assert_eq!(LooksConfig::from_json(&Value::Null), LooksConfig::default());
    assert_eq!(
        LooksConfig::from_json(&json!("frosted")),
        LooksConfig::default()
    );
    assert_eq!(LooksConfig::from_json(&json!({})), LooksConfig::default());
    for slot in Slot::ALL {
        assert_eq!(
            resolve_look_name(&LooksConfig::default(), slot, Some("foot"), Some("ns")),
            default_look_name(slot)
        );
    }
}

#[test]
fn look_round_trips_through_json() {
    let value = json!({
        "label": "Mine",
        "description": "My own",
        "inherits": "frosted",
        "blur_strength": 0.5,
        "dark": { "tint_color": "#000000AA" },
    });
    let look = Look::from_json(&value);
    assert_eq!(look.label.as_deref(), Some("Mine"));
    assert_eq!(look.description.as_deref(), Some("My own"));
    assert_eq!(look.material.inherits.as_deref(), Some("frosted"));
    assert_eq!(Look::from_json(&look.to_json()), look);
}

#[test]
fn looks_config_deserializes_through_from_json() {
    let value = json!({ "slots": { "apps": "clear" }, "layerDefaults": { "mask_feather": 0.2 } });
    let config: LooksConfig = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(config, LooksConfig::from_json(&value));
    assert_eq!(
        config.slots.get(&Slot::Apps).map(String::as_str),
        Some("clear")
    );
    assert_eq!(config.layer_defaults.mask_feather, Some(0.2));
}

#[test]
fn default_is_read_tolerantly() {
    let read = |value: Value| LooksConfig::from_json(&value).default;
    assert_eq!(
        read(json!({ "default": "clear" })).as_deref(),
        Some("clear")
    );
    assert_eq!(read(json!({ "default": null })), None);
    assert_eq!(read(json!({ "default": 3 })), None);
    assert_eq!(read(json!({})), None);
}

#[test]
fn default_sits_between_the_slot_and_the_slot_default() {
    let config = LooksConfig::from_json(&json!({
        "default": "frosted",
        "slots": { "shell": "solid", "small": "no-such-look" },
        "apps": { "foot": "pomme" },
        "layers": { "quickshell:bar": "glass" },
    }));
    let name = |slot, app, layer| resolve_look_name(&config, slot, app, layer);
    assert_eq!(name(Slot::Apps, None, None), "frosted");
    assert_eq!(name(Slot::Apps, Some("foot"), None), "pomme");
    assert_eq!(name(Slot::Shell, None, None), "solid");
    assert_eq!(name(Slot::Shell, None, Some("quickshell:bar")), "glass");
    assert_eq!(name(Slot::Small, None, None), "frosted");

    let unknown = LooksConfig::from_json(&json!({ "default": "no-such-look" }));
    for slot in Slot::ALL {
        assert_eq!(
            resolve_look_name(&unknown, slot, None, None),
            default_look_name(slot)
        );
    }
}

/// Runs `docs/glass-looks-vectors.json`, computed by an independent Python model of the spec
/// from `looks.json` and `builtins.json`: `default`, slots, per-app and per-layer entries,
/// unknown names, `null` tombstones, `inherits` chains, user looks over built-ins, preset-model
/// sections read through the migration, the fixed menu, and the fixed dialog material under a
/// `glass.dialog` entry.
#[test]
fn looks_vectors_match_expected() {
    #[derive(Deserialize)]
    struct VectorFile {
        vectors: Vec<Vector>,
        menu: Vec<MenuVector>,
        dialog: Vec<DialogVector>,
    }
    #[derive(Deserialize)]
    struct Vector {
        name: String,
        glass: Value,
        slot: Slot,
        #[serde(rename = "appId", default)]
        app_id: Option<String>,
        #[serde(default)]
        layer: Option<String>,
        dark: bool,
        #[serde(rename = "expectedName")]
        expected_name: String,
        expected: FlatMaterial,
    }
    #[derive(Deserialize)]
    struct MenuVector {
        dark: bool,
        expected: FlatMaterial,
    }
    #[derive(Deserialize)]
    struct DialogVector {
        name: String,
        glass: Value,
        dark: bool,
        expected: FlatMaterial,
    }

    let text = include_str!("../../../docs/glass-looks-vectors.json");
    let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
    assert!(!file.vectors.is_empty() && !file.menu.is_empty() && !file.dialog.is_empty());
    for vector in file.vectors {
        let config = LooksConfig::from_json(&vector.glass);
        let (app_id, layer) = (vector.app_id.as_deref(), vector.layer.as_deref());
        let name = &vector.name;
        assert_eq!(
            resolve_look_name(&config, vector.slot, app_id, layer),
            vector.expected_name,
            "{name}"
        );
        assert_eq!(
            resolve_look(&config, vector.slot, app_id, layer, vector.dark),
            vector.expected,
            "{name}"
        );
    }
    for vector in file.menu {
        assert_eq!(menu_material(vector.dark), vector.expected);
    }
    for vector in file.dialog {
        let over = dialog_override(&vector.glass);
        assert_eq!(
            dialog_material(over.as_ref(), vector.dark),
            vector.expected,
            "{}",
            vector.name
        );
    }
}

/// Runs `docs/glass-migration-vectors.json`, computed by the same independent Python model:
/// each `old` section must migrate to exactly `expected`, migrating again must change nothing,
/// and for every app in `windowParity` the migrated section must resolve slot apps exactly
/// like the `old` section draws its window.
#[test]
fn migration_vectors_match_expected() {
    #[derive(Deserialize)]
    struct VectorFile {
        vectors: Vec<Vector>,
    }
    #[derive(Deserialize)]
    struct Vector {
        name: String,
        old: Value,
        expected: Value,
        #[serde(rename = "windowParity", default)]
        window_parity: Vec<String>,
    }

    let text = include_str!("../../../docs/glass-migration-vectors.json");
    let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
    assert!(!file.vectors.is_empty());
    for vector in file.vectors {
        let name = &vector.name;
        let migrated = migrate_glass_json(&vector.old);
        assert_eq!(migrated, vector.expected, "{name}");
        assert_eq!(
            migrate_glass_json(&migrated),
            migrated,
            "{name}: idempotent"
        );

        let old = PresetSection::from_json(&vector.old);
        let read_old = LooksConfig::from_json(&vector.old);
        let read_new = LooksConfig::from_json(&migrated);
        for app in &vector.window_parity {
            for dark in [true, false] {
                let before = preset_window(&old, app, dark);
                for config in [&read_old, &read_new] {
                    let after = resolve_look(config, Slot::Apps, Some(app), None, dark);
                    assert_eq!(after, before, "{name}: app {app} (dark: {dark})");
                }
            }
        }
    }
}

/// Runs `docs/glass-migration-golden.json`, recorded from [`migrate_glass_json`] over every
/// built-in preset and material: each `input` must migrate to exactly `output`, and migrating
/// `output` again must change nothing.
#[test]
fn migration_golden_corpus_is_reproduced() {
    #[derive(Deserialize)]
    struct Corpus {
        entries: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        name: String,
        input: Value,
        output: Value,
    }

    let text = include_str!("../../../docs/glass-migration-golden.json");
    let corpus: Corpus = serde_json::from_str(text).expect("corpus is valid JSON");
    assert_eq!(corpus.entries.len(), 247);
    for entry in corpus.entries {
        let name = &entry.name;
        assert_eq!(migrate_glass_json(&entry.input), entry.output, "{name}");
        assert_eq!(
            migrate_glass_json(&entry.output),
            entry.output,
            "{name}: idempotent"
        );
    }
}

/// The real-world section: the user preset made for one app becomes that app's look, with the
/// light tint the user set and every other value of the default window.
#[test]
fn real_world_section_keeps_the_terminal_look() {
    let old = json!({
        "apps": { "foot": "test", "hyprnux-settings": null },
        "layers": { "quickshell:bar": null },
        "materials": { "test--window": { "inherits": "window", "light": {
            "blur_iterations": 2, "chromatic_aberration": 0.0,
            "lens_distortion": 0.4000000059604645, "self_sample": 0.0,
            "tint_color": "#141424B5", "xray": 0 } } },
        "preset": "hyprnux",
        "presets": { "contraste-lev-copie": null, "test": {
            "description": "", "inherits": "hyprnux", "label": "Terminal",
            "roles": { "window": "test--window" } } },
    });
    let migrated = migrate_glass_json(&old);
    assert_eq!(migrated.get("slots"), None);
    assert_eq!(migrated["apps"], json!({ "foot": "test" }));
    assert_eq!(migrated.get("layers"), None);
    assert_eq!(migrated["looks"]["test"]["label"], "Terminal");
    assert_eq!(migrated["looks"]["test"]["lens_distortion"], json!(0.4));
    assert_eq!(
        migrated["looks"]["test"]["light"]["tint_color"],
        "#141424B5"
    );

    let config = LooksConfig::from_json(&migrated);
    assert_eq!(
        resolve_look_name(&config, Slot::Apps, Some("foot"), None),
        "test"
    );
    assert_eq!(
        resolve_look_name(&config, Slot::Apps, Some("hyprnux-settings"), None),
        "hyprnux-apps"
    );
}

/// The veil zeroes exactly the fields that refract, split or rim the image and keeps every
/// other one, for every built-in look in both themes.
#[test]
fn veil_material_zeroes_the_optics_and_keeps_the_rest() {
    let config = LooksConfig::default();
    for name in builtin_look_names() {
        let config = LooksConfig::from_json(&json!({ "slots": { "small": name } }));
        for dark in [true, false] {
            let flat = resolve_look(&config, Slot::Small, None, None, dark);
            let veil = veil_material(flat);
            let expected = FlatMaterial {
                refraction_strength: 0.0,
                refraction_flow: 0.0,
                refraction_spread: 0.0,
                lens_distortion: 0.0,
                chromatic_aberration: 0.0,
                edge_thickness: 0.0,
                fresnel_strength: 0.0,
                specular_strength: 0.0,
                bevel_strength: 0.0,
                bevel_shadow: 0.0,
                edge_thickness_px: 0.0,
                edge_height: 0.0,
                fresnel_reflection: 0.0,
                focus_light: 0.0,
                frost: 0.0,
                ..flat
            };
            assert_eq!(veil, expected, "{name} dark={dark}");
            assert_eq!(veil_material(veil), veil, "{name}: idempotent");
        }
    }
    let flat = resolve_look(&config, Slot::Small, None, None, true);
    assert!(
        flat.refraction_strength > 0.0,
        "the default small look refracts"
    );
    assert_eq!(veil_material(flat).blur_strength, flat.blur_strength);
    assert_eq!(veil_material(flat).tint_color, flat.tint_color);

    let lens = FlatMaterial {
        edge_thickness_px: 20.0,
        edge_height: 30.0,
        fresnel_reflection: 0.4,
        focus_light: 0.5,
        frost: 1.0,
        ..flat
    };
    let veil = veil_material(lens);
    assert_eq!(
        (
            veil.edge_thickness_px,
            veil.edge_height,
            veil.fresnel_reflection
        ),
        (0.0, 0.0, 0.0),
        "the veil has no edge lens"
    );
    assert_eq!(
        (veil.focus_light, veil.frost),
        (0.0, 0.0),
        "nor active window light or frost"
    );
}

/// The fixed dialog material is the default small look with the five optics set for a panel, in
/// both themes: thinner rim, weaker refraction, lens and colour split, and a marked frost.
#[test]
fn dialog_material_is_the_small_look_with_panel_optics() {
    let config = LooksConfig::default();
    for dark in [true, false] {
        let small = resolve_look(&config, Slot::Small, None, None, dark);
        let expected = FlatMaterial {
            edge_thickness: 0.03,
            refraction_strength: 0.6,
            chromatic_aberration: 0.05,
            lens_distortion: 0.15,
            blur_strength: 1.5,
            ..small
        };
        assert_eq!(dialog_material(None, dark), expected, "dark={dark}");
    }
}

/// The dialog material is no look: no picker lists it, no slot can name it, and a `glass.dialog`
/// entry leaves the looks part of the section as it was.
#[test]
fn the_dialog_material_is_no_look() {
    for name in ["dialog", "hyprnux-dialog"] {
        assert!(!builtin_look_names().contains(&name), "{name} is listed");
        assert!(builtin_look(name).is_none(), "{name} is a look");
        let config = LooksConfig::from_json(&json!({ "default": name }));
        assert_eq!(
            resolve_look_name(&config, Slot::Small, None, None),
            "hyprnux-small"
        );
    }
    let with = json!({ "slots": { "small": "frosted" }, "dialog": { "blur_strength": 2.0 } });
    let without = json!({ "slots": { "small": "frosted" } });
    assert_eq!(
        LooksConfig::from_json(&with),
        LooksConfig::from_json(&without)
    );
    assert!(LooksConfig::from_json(&with).looks.is_empty());
}

/// `glass.dialog` overrides the fixed dialog material field by field, each theme part over its
/// own; a bad field is skipped, `inherits` is not read, and an absent, `null` or non-object
/// entry leaves the built-in material.
#[test]
fn glass_dialog_overrides_the_dialog_material_field_by_field() {
    let glass = json!({ "dialog": {
        "blur_strength": 2.0,
        "refraction_strength": "strong",
        "lens_distortion": null,
        "inherits": "frosted",
        "dark": { "tint_color": "#20202860" }
    }});
    let over = dialog_override(&glass).expect("an object is an override");
    assert_eq!(over.inherits, None);
    for dark in [true, false] {
        let builtin = dialog_material(None, dark);
        let flat = dialog_material(Some(&over), dark);
        let tint_color = if dark {
            0x2020_2860
        } else {
            builtin.tint_color
        };
        let expected = FlatMaterial {
            blur_strength: 2.0,
            tint_color,
            ..builtin
        };
        assert_eq!(flat, expected, "dark={dark}");
    }
    for glass in [
        json!({}),
        json!({ "dialog": null }),
        json!({ "dialog": 3 }),
        json!({ "dialog": "frosted" }),
        json!("not a section"),
    ] {
        assert_eq!(dialog_override(&glass), None, "{glass}");
    }
    let empty = dialog_override(&json!({ "dialog": {} })).expect("an empty object");
    assert_eq!(
        dialog_material(Some(&empty), true),
        dialog_material(None, true)
    );
}

/// The fields of a [`FlatMaterial`] as JSON, by name.
fn flat_map(flat: &FlatMaterial) -> serde_json::Map<String, Value> {
    match serde_json::to_value(flat).expect("a flat material serializes") {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

/// Whether a resolved value is the reference one: floats compared as `f32`, the shape both
/// sides narrow to, everything else as JSON.
fn same_value(actual: &Value, reference: &Value) -> bool {
    match (actual.as_f64(), reference.as_f64()) {
        (Some(a), Some(r)) if actual.is_f64() || reference.is_f64() => a as f32 == r as f32,
        _ => actual == reference,
    }
}

/// `flat` against one theme of `docs/glass-looks-reference.json`: every field listed there
/// unchanged, every other field at the plugin's default.
fn assert_matches_reference(flat: &FlatMaterial, reference: &Value, dark: bool, what: &str) {
    let reference = reference
        .as_object()
        .unwrap_or_else(|| panic!("{what}: reference"));
    let defaults = flat_map(&finalize(fill_defaults(MaterialFields::default(), dark)));
    let actual = flat_map(flat);
    assert_eq!(actual.len(), defaults.len());
    for (key, value) in &actual {
        match reference.get(key) {
            Some(expected) => assert!(
                same_value(value, expected),
                "{what} (dark: {dark}): {key} is {value}, was {expected}"
            ),
            None => assert_eq!(
                value, &defaults[key],
                "{what} (dark: {dark}): {key} is not at its default"
            ),
        }
    }
    for key in reference.keys() {
        assert!(actual.contains_key(key), "{what}: {key} is gone");
    }
}

/// The built-in looks, the fixed menu and the fixed dialog material resolve, in both themes,
/// to exactly the values of `docs/glass-looks-reference.json` for the fields listed there, and
/// every other field to the plugin's default.
#[test]
fn builtin_looks_keep_their_reference_values() {
    let text = include_str!("../../../docs/glass-looks-reference.json");
    let reference: Value = serde_json::from_str(text).expect("reference is valid JSON");
    let looks = reference["looks"].as_object().expect("looks");
    assert_eq!(looks.len(), 11);
    for (name, themes) in looks {
        assert!(builtin_look(name).is_some(), "{name} is still built in");
        let config = LooksConfig::from_json(&json!({ "slots": { "apps": name } }));
        for dark in [true, false] {
            let flat = resolve_look(&config, Slot::Apps, None, None, dark);
            let theme = if dark { "dark" } else { "light" };
            assert_matches_reference(&flat, &themes[theme], dark, name);
        }
    }
    for dark in [true, false] {
        let theme = if dark { "dark" } else { "light" };
        let menu = menu_material(dark);
        assert_matches_reference(&menu, &reference["menu"][theme], dark, "menu");
        let dialog = dialog_material(None, dark);
        assert_matches_reference(&dialog, &reference["dialog"][theme], dark, "dialog");
    }
}

/// The edge lens, focus light and frost fields at the plugin's defaults, as JSON.
fn material_field_defaults() -> Value {
    json!({
        "edge_thickness_px": 0.0,
        "edge_height": 0.0,
        "fresnel_reflection": 0.0,
        "focus_light": 0.0,
        "focus_light_color": "#FFFFFF00",
        "frost": 0.0,
        "frost_blur": 3.0,
    })
}

/// The edge lens, focus light and frost fields at their defaults, less the ones the built-in
/// look `name` sets itself in any of its parts (`hyprnux-terminal` sets some in light).
fn material_field_defaults_unset_by(name: &str) -> Value {
    let looks: Value = serde_json::from_str(EMBEDDED_LOOKS).expect("looks.json");
    let look = looks["looks"]
        .as_array()
        .expect("looks")
        .iter()
        .find(|look| look["name"] == name)
        .unwrap_or_else(|| panic!("{name} is in looks.json"));
    let mut defaults = material_field_defaults();
    let fields = defaults.as_object_mut().expect("defaults");
    for part in [look, &look["dark"], &look["light"]] {
        if let Some(part) = part.as_object() {
            fields.retain(|key, _| !part.contains_key(key));
        }
    }
    defaults
}

/// A look setting the edge lens, focus light and frost fields to their defaults, in its shared
/// part or in either theme's, resolves exactly like the same look without them, for every
/// built-in look (each field it does not set itself), the menu and the dialog.
#[test]
fn material_fields_at_their_default_change_nothing() {
    for name in builtin_look_names() {
        let defaults = material_field_defaults_unset_by(name);
        let without = LooksConfig::from_json(&json!({
            "slots": { "apps": "mine" },
            "looks": { "mine": { "inherits": name } },
        }));
        let mut with_shared = defaults.clone();
        with_shared["inherits"] = json!(name);
        let shared = json!({ "slots": { "apps": "mine" }, "looks": { "mine": with_shared } });
        let themed = json!({ "slots": { "apps": "mine" }, "looks": { "mine": {
            "inherits": name, "dark": defaults, "light": defaults } } });
        let over_builtin = json!({ "slots": { "apps": name }, "looks": { name: defaults } });
        for dark in [true, false] {
            let expected = resolve_look(&without, Slot::Apps, None, None, dark);
            for glass in [&shared, &themed, &over_builtin] {
                let config = LooksConfig::from_json(glass);
                assert_eq!(
                    resolve_look(&config, Slot::Apps, None, None, dark),
                    expected,
                    "{name} (dark: {dark}): {glass}"
                );
            }
        }
    }
    let over = dialog_override(&json!({ "dialog": material_field_defaults() }));
    for dark in [true, false] {
        assert_eq!(
            dialog_material(over.as_ref(), dark),
            dialog_material(None, dark)
        );
    }
}

/// `frost_blur`'s neutral value is the plugin's `3.0`, not `0`: a look setting it to `3.0`
/// flattens exactly like one without it, and `0` turns the extra blur off.
#[test]
fn frost_blur_three_is_the_unset_value() {
    let read = |look: Value| {
        let config =
            LooksConfig::from_json(&json!({ "default": "mine", "looks": { "mine": look } }));
        resolve_look(&config, Slot::Shell, None, None, true)
    };
    let without = read(json!({ "inherits": "frosted" }));
    assert_eq!(without.frost_blur, 3.0);
    assert_eq!(
        read(json!({ "inherits": "frosted", "frost_blur": 3.0 })),
        without
    );
    assert_eq!(read(json!({ "frost_blur": 0.0 })).frost_blur, 0.0);
}

/// The edge lens, focus light and frost fields are clamped as the plugin reads them.
#[test]
fn material_fields_are_clamped_to_the_plugin_ranges() {
    let flat = |look: Value| {
        let config =
            LooksConfig::from_json(&json!({ "default": "mine", "looks": { "mine": look } }));
        resolve_look(&config, Slot::Apps, None, None, false)
    };
    let high = flat(json!({
        "edge_thickness_px": 4000.0, "edge_height": 900.0, "fresnel_reflection": 1.5,
        "focus_light": 3.0, "frost": 2.0, "frost_blur": 25.0,
    }));
    assert_eq!(
        (
            high.edge_thickness_px,
            high.edge_height,
            high.fresnel_reflection
        ),
        (4000.0, 500.0, 1.0)
    );
    assert_eq!(
        (high.focus_light, high.frost, high.frost_blur),
        (1.0, 1.0, 10.0)
    );
    let low = flat(json!({
        "edge_thickness_px": -1.0, "edge_height": -2.0, "fresnel_reflection": -0.1,
        "focus_light": -3.0, "frost": -2.0, "frost_blur": -25.0,
    }));
    for (key, value) in flat_map(&low) {
        if material_field_defaults().get(&key).is_some() && key != "focus_light_color" {
            assert_eq!(value, json!(0.0), "{key}");
        }
    }
    let huge = flat(json!({ "edge_thickness_px": 1e39, "edge_height": 1e39 }));
    assert_eq!((huge.edge_thickness_px, huge.edge_height), (0.0, 500.0));
    let nan = MaterialFields {
        edge_thickness_px: Some(f32::NAN),
        edge_height: Some(f32::NAN),
        fresnel_reflection: Some(f32::NAN),
        focus_light: Some(f32::NAN),
        frost: Some(f32::NAN),
        frost_blur: Some(f32::NAN),
        ..MaterialFields::default()
    };
    let nan = finalize(fill_defaults(nan, true));
    assert_eq!(
        [
            nan.edge_thickness_px,
            nan.edge_height,
            nan.fresnel_reflection
        ],
        [0.0; 3]
    );
    assert_eq!([nan.focus_light, nan.frost, nan.frost_blur], [0.0; 3]);
}

/// `smoked` and `milky` are not built-in looks: a section naming one reads it like any unknown
/// name. A slot, app or layer entry falls to the next step of the resolution order, and a user
/// look inheriting from one keeps only its own fields over the plugin's defaults.
#[test]
fn smoked_and_milky_read_as_unknown_looks() {
    let name = |glass: Value, slot: Slot, app_id: Option<&str>, namespace: Option<&str>| {
        resolve_look_name(&LooksConfig::from_json(&glass), slot, app_id, namespace)
    };
    let flat = |glass: Value, slot: Slot, app_id: Option<&str>, namespace: Option<&str>| {
        let config = LooksConfig::from_json(&glass);
        [true, false].map(|dark| resolve_look(&config, slot, app_id, namespace, dark))
    };
    for look in ["smoked", "milky"] {
        assert!(builtin_look(look).is_none(), "{look} is not built in");
        assert!(!builtin_look_names().contains(&look));

        let slot = json!({ "slots": { "apps": look } });
        assert_eq!(
            name(slot.clone(), Slot::Apps, None, None),
            default_look_name(Slot::Apps)
        );
        assert_eq!(
            flat(slot, Slot::Apps, None, None),
            flat(json!({}), Slot::Apps, None, None)
        );
        let slot_and_default = json!({ "default": "frosted", "slots": { "apps": look } });
        assert_eq!(
            name(slot_and_default.clone(), Slot::Apps, None, None),
            "frosted"
        );
        assert_eq!(
            flat(slot_and_default, Slot::Apps, None, None),
            flat(json!({ "default": "frosted" }), Slot::Apps, None, None)
        );

        let app = Some("foot");
        assert_eq!(
            name(json!({ "apps": { "foot": look } }), Slot::Apps, app, None),
            default_look_name(Slot::Apps)
        );
        assert_eq!(
            name(
                json!({ "slots": { "apps": "clear" }, "apps": { "foot": look } }),
                Slot::Apps,
                app,
                None
            ),
            "clear"
        );
        assert_eq!(
            name(
                json!({ "default": "frosted", "apps": { "foot": look } }),
                Slot::Apps,
                app,
                None
            ),
            "frosted"
        );

        let bar = Some("quickshell:bar");
        let layer = json!({ "layers": { "quickshell:bar": look } });
        assert_eq!(
            name(layer.clone(), Slot::Shell, None, bar),
            default_look_name(Slot::Shell)
        );
        assert_eq!(
            flat(layer, Slot::Shell, None, bar),
            flat(json!({}), Slot::Shell, None, bar)
        );
        assert_eq!(
            name(
                json!({ "slots": { "shell": "glass" }, "layers": { "quickshell:bar": look } }),
                Slot::Shell,
                None,
                bar
            ),
            "glass"
        );
        assert_eq!(
            name(
                json!({ "default": "frosted", "layers": { "quickshell:bar": look } }),
                Slot::Shell,
                None,
                bar
            ),
            "frosted"
        );

        // An unknown `inherits` adds nothing: the look is its own fields over the plugin's
        // defaults, the same as with any other unknown parent or with no parent at all.
        let mine = |inherits: Option<&str>| {
            let mut look = json!({ "blur_strength": 2.0 });
            if let Some(parent) = inherits {
                look["inherits"] = json!(parent);
            }
            json!({ "slots": { "apps": "mine" }, "looks": { "mine": look } })
        };
        assert_eq!(name(mine(Some(look)), Slot::Apps, None, None), "mine");
        let inherited = flat(mine(Some(look)), Slot::Apps, None, None);
        assert_eq!(
            inherited,
            flat(mine(Some("no-such-look")), Slot::Apps, None, None)
        );
        assert_eq!(inherited, flat(mine(None), Slot::Apps, None, None));
        for (material, dark) in inherited.iter().zip([true, false]) {
            assert_eq!(material.blur_strength, 2.0);
            let unset = finalize(fill_defaults(
                MaterialFields {
                    blur_strength: Some(2.0),
                    ..Default::default()
                },
                dark,
            ));
            assert_eq!(*material, unset, "dark: {dark}");
        }
    }
}

/// A migrated look names the edge lens, focus light and frost fields only when the preset's
/// window material sets them off their default, and keeps every value it does set.
#[test]
fn migration_writes_material_fields_only_when_set() {
    let plain = migrate_glass_json(&json!({
        "presets": { "mine": { "label": "Mine", "inherits": "frosted" } },
    }));
    let look = plain["looks"]["mine"].as_object().expect("a look");
    for key in material_field_defaults().as_object().unwrap().keys() {
        assert!(!look.contains_key(key), "{key} written at its default");
        for theme in ["dark", "light"] {
            assert!(
                look.get(theme).and_then(|t| t.get(key)).is_none(),
                "{theme}.{key}"
            );
        }
    }

    let old = json!({
        "presets": { "mine": { "roles": { "window": "m" } } },
        "apps": { "foot": "mine" },
        "materials": { "m": {
            "inherits": "window", "frost": 0.4, "frost_blur": 3.0,
            "dark": { "focus_light": 0.5 }, "light": { "edge_height": 30.0 },
        } },
    });
    let migrated = migrate_glass_json(&old);
    let look = &migrated["looks"]["mine"];
    assert_eq!(look["frost"], json!(0.4));
    assert!(look.get("frost_blur").is_none(), "3.0 is the default");
    assert_eq!(look["dark"]["focus_light"], json!(0.5));
    assert_eq!(look["light"]["focus_light"], json!(0.0));
    assert_eq!(look["light"]["edge_height"], json!(30.0));
    assert_eq!(look["dark"]["edge_height"], json!(0.0));
    let before = PresetSection::from_json(&old);
    let after = LooksConfig::from_json(&migrated);
    for dark in [true, false] {
        assert_eq!(
            resolve_look(&after, Slot::Apps, Some("foot"), None, dark),
            preset_window(&before, "foot", dark),
            "dark: {dark}"
        );
    }
}

/// Runs `docs/glass-role-material-vectors.json`, written from hyprnux-shell's own glass.lua
/// generator (GlassLua.mjs's roleMaterial) by `docs/glass-role-material-vectors.mjs`: for each
/// section, role and look, [`default_role_material`] answers `None` exactly where the shell does
/// not take the preset model's role material, and otherwise the same fields, set and unset, part
/// by part, with the values JavaScript has read as `f32` the way this crate reads every material.
#[test]
fn role_material_vectors_match_the_shell() {
    #[derive(Deserialize)]
    struct VectorFile {
        vectors: Vec<Vector>,
    }
    #[derive(Deserialize)]
    struct Vector {
        name: String,
        glass: Value,
        look: String,
        role: Role,
        expected: Option<Parts>,
    }
    #[derive(Deserialize)]
    struct Parts {
        shared: Value,
        dark: Value,
        light: Value,
    }
    /// The keys a part sets, as this crate writes them.
    fn keys(fields: MaterialFields) -> Vec<String> {
        let material = Material {
            shared: fields,
            ..Material::default()
        };
        let mut keys: Vec<String> = material
            .to_json()
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }
    fn part_keys(part: &Value) -> Vec<String> {
        let mut keys: Vec<String> = part
            .as_object()
            .expect("a part is an object")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    let text = include_str!("../../../docs/glass-role-material-vectors.json");
    let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
    assert_eq!(file.vectors.len(), 13 * 7 * 4);
    let mut taken = 0;
    for vector in file.vectors {
        let what = format!("{} / {} / {}", vector.name, vector.role, vector.look);
        let config = LooksConfig::from_json(&vector.glass);
        let actual = default_role_material(&config, &vector.look, vector.role);
        let Some(expected) = vector.expected else {
            assert_eq!(actual, None, "{what}");
            continue;
        };
        taken += 1;
        let actual =
            actual.unwrap_or_else(|| panic!("{what}: the shell takes the preset model's material"));
        assert_eq!(actual.inherits, None, "{what}: flattened");
        for (part, fields, expected) in [
            ("shared", actual.shared, &expected.shared),
            ("dark", actual.dark, &expected.dark),
            ("light", actual.light, &expected.light),
        ] {
            assert_eq!(keys(fields), part_keys(expected), "{what}: {part} keys");
            assert_eq!(
                fields,
                Material::from_json(expected).shared,
                "{what}: {part}"
            );
        }
    }
    assert_eq!(taken, 60);
}

/// The shell's two role materials of its own on the default look: the notification card's
/// stronger blur and the dialog's refraction, both from the preset model's `builtins.json`.
#[test]
fn default_role_material_keeps_the_notification_and_dialog_materials() {
    let config = LooksConfig::default();
    let notification = default_role_material(&config, "hyprnux-shell", Role::Notification)
        .expect("the shell slot's default look");
    assert_eq!(notification.shared.blur_strength, Some(2.0));
    let panel = default_role_material(&config, "hyprnux-shell", Role::Panel).expect("default");
    assert_eq!(panel.shared.blur_strength, Some(1.0));
    let dialog = default_role_material(&config, "hyprnux-small", Role::Dialog).expect("default");
    assert_eq!(dialog.shared.blur_strength, Some(0.5));
    assert_eq!(dialog.shared.refraction_strength, Some(3.5));
    assert_eq!(dialog.shared.refraction_spread, Some(0.55));
}

/// The menu and the veil never take the preset model's role material, nor does a look that is
/// not the role's slot default, nor a slot default whose material the user edited.
#[test]
fn default_role_material_is_none_outside_the_unedited_default_look() {
    let config = LooksConfig::default();
    assert_eq!(
        default_role_material(&config, "hyprnux-apps", Role::Menu),
        None
    );
    assert_eq!(
        default_role_material(&config, "hyprnux-small", Role::Scrim),
        None
    );
    assert_eq!(
        default_role_material(&config, "frosted", Role::Window),
        None
    );
    assert_eq!(
        default_role_material(&config, "hyprnux-shell", Role::Window),
        None
    );
    let edited = LooksConfig::from_json(
        &json!({ "looks": { "hyprnux-apps": { "dark": { "brightness": 0.5 } } } }),
    );
    assert_eq!(
        default_role_material(&edited, "hyprnux-apps", Role::Window),
        None
    );
    let relabelled =
        LooksConfig::from_json(&json!({ "looks": { "hyprnux-apps": { "label": "Mine" } } }));
    assert_eq!(
        default_role_material(&relabelled, "hyprnux-apps", Role::Window),
        default_role_material(&config, "hyprnux-apps", Role::Window)
    );
}

/// The hyprglass 0.11 fields of the default look are no edit: they are laid over the role's
/// material, part by part, and nothing else of the look is.
#[test]
fn default_role_material_lays_the_late_fields_over_the_role() {
    let config = LooksConfig::from_json(&json!({
        "looks": { "hyprnux-shell": { "edge_height": 12.0, "light": { "frost": 0.5 } } },
    }));
    let plain = default_role_material(&LooksConfig::default(), "hyprnux-shell", Role::Notification)
        .unwrap();
    let laid = default_role_material(&config, "hyprnux-shell", Role::Notification).unwrap();
    assert_eq!(laid.shared.edge_height, Some(12.0));
    assert_eq!(laid.light.frost, Some(0.5));
    assert_eq!(laid.dark.frost, None);
    let back = Material {
        shared: MaterialFields {
            edge_height: None,
            ..laid.shared
        },
        light: MaterialFields {
            frost: None,
            ..laid.light
        },
        ..laid
    };
    assert_eq!(back, plain);
}
