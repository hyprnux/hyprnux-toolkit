//! Glass looks: one material per look, a default style, three slots that each take a look, and
//! two fixed materials beside them, one for menus and one for dialogs that ask for it.
//!
//! ## Vocabulary
//!
//! - **Look** ([`Look`]): one glass [`Material`] (the same hyprglass fields, optional `dark` and
//!   `light` overrides, an optional `inherits` naming another look), plus an optional label and
//!   description for a picker.
//! - **Slot** ([`Slot`]): where a look applies.
//!   - `apps`: app windows.
//!   - `shell`: the shell's layer surfaces (bar, pop-outs, notifications, OSD, ...).
//!   - `small`: small elements: dialogs, the dim veil behind them, glass buttons inside a window.
//!     It is also the compositor's single subsurface material.
//!     The veil takes the small look's blur and tint without its optics ([`veil_material`]):
//!     it never refracts, splits colours or rims the page behind it.
//! - **Menu**: dropdowns and pickers use one fixed built-in material ([`menu_material`]). It
//!   belongs to no slot and no setting changes it.
//! - **Dialog**: a dialog panel that asks for it draws one fixed built-in material
//!   ([`dialog_material`]): the `hyprnux-small` look with panel-sized optics (a thinner rim,
//!   weaker refraction, lens and colour split) and a marked frost. It belongs to no slot and is
//!   no look, so no picker lists it; `glass.dialog` overrides it field by field. Its veil has
//!   no value of its own: it is the small look's veil ([`veil_material`]) with this material's
//!   blur.
//!
//! ## The `glass` section of appearance.json
//!
//! ```json
//! "glass": {
//!   "default": "frosted",
//!   "slots": { "shell": "my-bar" },
//!   "apps": { "foot": "clear" },
//!   "layers": { "quickshell:bar": "subtle" },
//!   "looks": {
//!     "my-bar": { "label": "My bar", "inherits": "hyprnux-shell", "blur_strength": 2.0 }
//!   },
//!   "layerDefaults": { "mask_threshold": 0.001 },
//!   "dialog": { "blur_strength": 2.0, "dark": { "tint_color": "#20202860" } }
//! }
//! ```
//!
//! - `default`: the desktop's default style, a look name (built-in or user). Every slot without
//!   an entry of its own in `slots` uses it. Left out, or naming no known look, each slot uses
//!   its own built-in Hyprnux look.
//! - `slots`: the look each slot uses, over `default`; a slot left out inherits `default`.
//! - `apps`: app id to look, for app windows only.
//! - `layers`: full layer namespace to look, for the shell's layer surfaces.
//! - `looks`: the user's own looks by name. A name that matches a built-in look overrides it
//!   field by field (label, description, `inherits`, then each field of the shared, `dark` and
//!   `light` parts), never wholesale.
//! - `layerDefaults`: compositor-wide layer options, read by [`LayerDefaults`].
//! - `dialog`: fields laid over the fixed dialog material, read by [`dialog_override`]: the
//!   material shape (fields, optional `dark` and `light` parts), `inherits` not read. Each set
//!   field wins over the built-in one; a bad field is skipped with a warning.
//!
//! A JSON `null` at any depth means the key is absent. [`LooksConfig::from_json`] skips a bad
//! entry with a warning on stderr and keeps its siblings. A section that has none of `default`,
//! `slots` and `looks`, but has a key of the preset model (`preset`, `presets` or `materials`),
//! is read through [`migrate_glass_json`] first, so an unmigrated file reads the same
//! everywhere.
//!
//! ## Built-in looks
//!
//! The built-in looks ship in the embedded `looks.json`, in display order:
//!
//! - `hyprnux-apps`, `hyprnux-shell` and `hyprnux-small`, the defaults of the `apps`, `shell` and
//!   `small` slots ([`default_look_name`]): what a slot uses when neither `slots` nor `default`
//!   names a look.
//! - The alternative styles `frosted`, `clear`, `solid`, `high_contrast`, `subtle`, `glass` and
//!   `pomme`.
//! - `hyprnux-terminal`, the terminal's glass: a new account's `apps.foot`.
//!
//! Their values are exactly the ones of the preset model's `builtins.json`: `hyprnux-apps`,
//! `hyprnux-shell` and `hyprnux-small` carry its `window`, `ui` and `item-clear` materials, each
//! alternative style carries the window material of the preset of the same name, its
//! `inherits` chain flattened, and the fixed menu carries its `menu` material. The fixed
//! dialog material (`dialog`) has no counterpart there: it is `hyprnux-small` with
//! `edge_thickness`, `refraction_strength`, `chromatic_aberration`, `lens_distortion` and
//! `blur_strength` set for a panel a few hundred pixels wide. Nor has `hyprnux-terminal`, which
//! has no preset: its values are its own.
//!
//! ## Resolution
//!
//! [`resolve_look_name`] picks the look of a slot, first match wins:
//!
//! 1. For slot `apps` with an app id, `apps[app_id]`; with a layer namespace, `layers[namespace]`;
//!    each only when it names a known look (built-in or user).
//! 2. `slots[slot]`, when it names a known look.
//! 3. `default`, when it names a known look.
//! 4. The slot's built-in Hyprnux look ([`default_look_name`]).
//!
//! An unknown name falls through to the next step, never an error. [`resolve_look`] then
//! flattens that look's `inherits` chain (at most eight levels, stopping at a repeat; a field set
//! closer to the look wins; the shared, `dark` and `light` parts are chained apart), lays the
//! requested theme's part over the shared one, and fills every field still unset with the
//! hyprglass plugin's own defaults, giving a complete [`FlatMaterial`].
//!
//! ## Migration from presets and roles
//!
//! [`migrate_glass_json`] turns a preset-model section into a looks section, one way:
//!
//! - `preset`: `"hyprnux"`, `"clear_menus"` (menus are fixed), unknown or absent give no
//!   `default`; any other built-in or user preset becomes `"default"` naming the look of the
//!   same name, and `slots` stays empty.
//! - Each user preset becomes a look of the same name holding the preset's resolved window
//!   material, fully flattened, with `dark` and `light` overrides where the two themes differ,
//!   so every value is kept. The edge lens, focus light and frost fields are written only where
//!   they are not the plugin's default.
//! - `apps` and `layers` keep their entries, except those naming `"hyprnux"` or `"clear_menus"`
//!   (the default) and the `null` ones.
//! - `materials` and `presets` go; `layerDefaults` and unknown keys are kept as they are.

mod migrate;
pub(crate) mod preset_model;

pub use migrate::migrate_glass_json;

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::flat::{fill_defaults, finalize, flatten_material, prune_nulls, FlatMaterial};
use super::layer_defaults::LayerDefaults;
use super::material::{Material, MaterialFields, Role};

/// The embedded source of truth for the built-in looks and the fixed menu and dialog materials.
pub(crate) const EMBEDDED_LOOKS: &str = include_str!("../looks.json");

/// Where a look applies. See this module's doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Slot {
    /// App windows.
    Apps,
    /// The shell's layer surfaces: bar, pop-outs, notifications, OSD.
    Shell,
    /// Small elements: dialogs, their dim veil, glass buttons inside a window, and the
    /// compositor's single subsurface material.
    Small,
}

impl Slot {
    /// Every slot, in the order the docs and pickers list them.
    pub const ALL: [Slot; 3] = [Slot::Apps, Slot::Shell, Slot::Small];

    /// The slot's key in `glass.slots`: `"apps"`, `"shell"` or `"small"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Slot::Apps => "apps",
            Slot::Shell => "shell",
            Slot::Small => "small",
        }
    }

    /// The slot named `name` (one of [`Self::as_str`]'s keys), `None` for anything else.
    pub fn parse(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|slot| slot.as_str() == name)
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One look: a material plus the words a picker shows. In JSON the label, the description and
/// the material's own keys share one object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// The name a picker shows, when the look has one.
    pub label: Option<String>,
    /// One line about the look, when it has one.
    pub description: Option<String>,
    /// The glass itself. Its `inherits` names another look.
    pub material: Material,
}

impl Look {
    /// Reads one look object, tolerantly: a `label` or `description` that is not a string is
    /// dropped with a warning, and [`Material::from_json`] drops a bad field on its own.
    pub fn from_json(value: &Value) -> Self {
        let text = |key: &str| match value.get(key) {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(other) => {
                eprintln!("hyprnux-ui: glass look {key} is not a string ({other}); ignoring it");
                None
            }
        };
        Look {
            label: text("label"),
            description: text("description"),
            material: Material::from_json(value),
        }
    }

    /// The inverse of [`Self::from_json`]: the material's object with `label` and
    /// `description` added when set.
    pub fn to_json(&self) -> Value {
        let mut value = self.material.to_json();
        if let Some(map) = value.as_object_mut() {
            if let Some(label) = &self.label {
                map.insert("label".to_string(), Value::String(label.clone()));
            }
            if let Some(description) = &self.description {
                map.insert(
                    "description".to_string(),
                    Value::String(description.clone()),
                );
            }
        }
        value
    }
}

struct BuiltinLooks {
    names: Vec<String>,
    looks: HashMap<String, Look>,
    menu: Material,
    dialog: Material,
}

fn builtin_looks() -> &'static BuiltinLooks {
    static LOOKS: OnceLock<BuiltinLooks> = OnceLock::new();
    LOOKS.get_or_init(|| {
        let raw: Value =
            serde_json::from_str(EMBEDDED_LOOKS).expect("embedded glass/looks.json is valid JSON");
        let mut names = Vec::new();
        let mut looks = HashMap::new();
        for entry in raw
            .get("looks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .expect("every embedded look has a name");
            names.push(name.to_string());
            looks.insert(name.to_string(), Look::from_json(entry));
        }
        let menu = Material::from_json(raw.get("menu").unwrap_or(&Value::Null));
        let dialog = Material::from_json(raw.get("dialog").unwrap_or(&Value::Null));
        BuiltinLooks {
            names,
            looks,
            menu,
            dialog,
        }
    })
}

/// Every built-in look's name, in display order: the three slot defaults, then the alternative
/// styles. A user look with a new name is not listed.
pub fn builtin_look_names() -> Vec<&'static str> {
    builtin_looks().names.iter().map(String::as_str).collect()
}

/// One built-in look by name, `None` when `name` is not a built-in look.
pub fn builtin_look(name: &str) -> Option<&'static Look> {
    builtin_looks().looks.get(name)
}

/// The look a slot uses when nothing else is set: its built-in Hyprnux look.
pub fn default_look_name(slot: Slot) -> &'static str {
    match slot {
        Slot::Apps => "hyprnux-apps",
        Slot::Shell => "hyprnux-shell",
        Slot::Small => "hyprnux-small",
    }
}

/// The looks part of the appearance.json `"glass"` section. See this module's doc for the
/// shape; [`Default`] is an empty section, every slot on its default look.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LooksConfig {
    /// The desktop's default style: the look every slot without an entry in `slots` uses, by
    /// name. `None` leaves each slot on its own built-in Hyprnux look.
    pub default: Option<String>,
    /// The look each slot uses, by name, over `default`.
    pub slots: HashMap<Slot, String>,
    /// App id to look name, for app windows.
    pub apps: HashMap<String, String>,
    /// Full layer namespace (such as `"quickshell:bar"`) to look name.
    pub layers: HashMap<String, String>,
    /// The user's own looks by name, each overriding a built-in look of the same name field by
    /// field.
    pub looks: HashMap<String, Look>,
    /// The compositor-wide layer options of `glass.layerDefaults`.
    pub layer_defaults: LayerDefaults,
}

impl LooksConfig {
    /// Reads the `"glass"` section, tolerantly: anything but an object is an empty section, a
    /// `null` at any depth is an absent key, and a bad entry is skipped with a warning on stderr
    /// without its siblings. A preset-model section (no `default`, `slots` nor `looks`, but
    /// `preset`, `presets` or `materials`) is read through [`migrate_glass_json`] first.
    pub fn from_json(glass: &Value) -> Self {
        let pruned = prune_nulls(glass);
        match pruned.as_object() {
            Some(map) if migrate::is_preset_shaped(map) => {
                Self::from_looks_shape(&migrate_glass_json(&pruned))
            }
            Some(_) => Self::from_looks_shape(&pruned),
            None => Self::default(),
        }
    }

    fn from_looks_shape(glass: &Value) -> Self {
        let mut config = LooksConfig {
            layer_defaults: LayerDefaults::from_glass_json(glass),
            ..LooksConfig::default()
        };
        let Some(map) = glass.as_object() else {
            return config;
        };

        match map.get("default") {
            None => {}
            Some(Value::String(name)) => config.default = Some(name.clone()),
            Some(other) => {
                eprintln!("hyprnux-ui: glass.default is not a string ({other}); ignoring it");
            }
        }
        for (key, name) in string_entries(map, "slots") {
            match Slot::parse(&key) {
                Some(slot) => {
                    config.slots.insert(slot, name);
                }
                None => eprintln!(
                    "hyprnux-ui: glass.slots.{key} is not a slot (apps, shell, small); ignoring it"
                ),
            }
        }
        config.apps = string_entries(map, "apps").collect();
        config.layers = string_entries(map, "layers").collect();

        for (name, value) in object_entries(map, "looks") {
            if value.is_object() {
                config.looks.insert(name.clone(), Look::from_json(value));
            } else {
                eprintln!("hyprnux-ui: glass.looks.{name} is not an object; ignoring it");
            }
        }
        config
    }
}

impl<'de> Deserialize<'de> for LooksConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(LooksConfig::from_json(&value))
    }
}

/// The entries of the object at `map[section]`, with a warning when `section` is there but is
/// not an object.
fn object_entries<'a>(
    map: &'a Map<String, Value>,
    section: &str,
) -> impl Iterator<Item = (&'a String, &'a Value)> {
    let object = match map.get(section) {
        None => None,
        Some(Value::Object(object)) => Some(object),
        Some(other) => {
            eprintln!("hyprnux-ui: glass.{section} is not an object ({other}); ignoring it");
            None
        }
    };
    object.into_iter().flatten()
}

/// [`object_entries`] keeping only the string values, with a warning for each other one.
fn string_entries<'a>(
    map: &'a Map<String, Value>,
    section: &'a str,
) -> impl Iterator<Item = (String, String)> + 'a {
    object_entries(map, section).filter_map(move |(key, value)| match value.as_str() {
        Some(name) => Some((key.clone(), name.to_string())),
        None => {
            eprintln!("hyprnux-ui: glass.{section}.{key} is not a string ({value}); ignoring it");
            None
        }
    })
}

/// The built-in looks with the user's looks laid over them field by field.
fn merged_looks(config: &LooksConfig) -> HashMap<String, Look> {
    let mut merged = builtin_looks().looks.clone();
    for (name, over) in &config.looks {
        match merged.get_mut(name) {
            Some(existing) => {
                if over.label.is_some() {
                    existing.label.clone_from(&over.label);
                }
                if over.description.is_some() {
                    existing.description.clone_from(&over.description);
                }
                let (material, over) = (&mut existing.material, &over.material);
                material.shared = over.shared.overlay(material.shared);
                material.dark = over.dark.overlay(material.dark);
                material.light = over.light.overlay(material.light);
                if over.inherits.is_some() {
                    material.inherits.clone_from(&over.inherits);
                }
            }
            None => {
                merged.insert(name.clone(), over.clone());
            }
        }
    }
    merged
}

fn look_name_in(
    looks: &HashMap<String, Look>,
    config: &LooksConfig,
    slot: Slot,
    app_id: Option<&str>,
    namespace: Option<&str>,
) -> String {
    let known = |name: Option<&String>| name.filter(|name| looks.contains_key(*name)).cloned();
    let per_app = match (slot, app_id) {
        (Slot::Apps, Some(app_id)) => known(config.apps.get(app_id)),
        _ => None,
    };
    per_app
        .or_else(|| namespace.and_then(|namespace| known(config.layers.get(namespace))))
        .or_else(|| known(config.slots.get(&slot)))
        .or_else(|| known(config.default.as_ref()))
        .unwrap_or_else(|| default_look_name(slot).to_string())
}

/// The name of the look `slot` uses, for an app window (`app_id`, slot [`Slot::Apps`] only) or
/// a layer surface (`namespace`). See this module's doc for the order; never fails.
pub fn resolve_look_name(
    config: &LooksConfig,
    slot: Slot,
    app_id: Option<&str>,
    namespace: Option<&str>,
) -> String {
    look_name_in(&merged_looks(config), config, slot, app_id, namespace)
}

/// The complete material of the look [`resolve_look_name`] picks, in the dark or light theme.
pub fn resolve_look(
    config: &LooksConfig,
    slot: Slot,
    app_id: Option<&str>,
    namespace: Option<&str>,
    dark: bool,
) -> FlatMaterial {
    let looks = merged_looks(config);
    let name = look_name_in(&looks, config, slot, app_id, namespace);
    let materials: HashMap<String, Material> = looks
        .into_iter()
        .map(|(name, look)| (name, look.material))
        .collect();
    flat_material(&materials, &name, dark)
}

/// The slot whose look gives `role` its material: `window` the `apps` slot's, `panel` and
/// `notification` the `shell` slot's, `item`, `scrim` and `dialog` the `small` slot's. `menu`
/// has none: menus keep one fixed material.
fn role_slot(role: Role) -> Option<Slot> {
    match role {
        Role::Window => Some(Slot::Apps),
        Role::Panel | Role::Notification => Some(Slot::Shell),
        Role::Item | Role::Scrim | Role::Dialog => Some(Slot::Small),
        Role::Menu => None,
    }
}

/// Whether the user's entry of a look changes its material: an `inherits`, or a field of the
/// shared, `dark` or `light` part other than the hyprglass 0.11 ones. A new label or
/// description alone is no edit.
fn edits_material(look: &Look) -> bool {
    let material = &look.material;
    material.inherits.is_some()
        || [material.shared, material.dark, material.light]
            .into_iter()
            .any(|fields| fields.without_late_fields() != MaterialFields::default())
}

/// The material `role` keeps on its slot's unedited built-in Hyprnux look: the one the preset
/// model's built-in `hyprnux` preset gave that role (`builtins.json`: the notification card's
/// `ui-notification`, blur 2.0; the dialog's `dialog`, blur 0.5, refraction 3.5, spread 0.55),
/// with the hyprglass 0.11 fields the look sets laid over it, part by part. Flattened, never
/// filled: a field the material leaves unset stays `None`, and `inherits` is `None`.
///
/// `look_name` is the look `role` resolved to ([`resolve_look_name`] for the role's slot). `None`
/// when that branch does not apply, and the role takes its look's own material instead: the
/// menu (one fixed material), the veil (`scrim`, its look's material without its optics, see
/// [`veil_material`]), a look other than the default of the role's slot, or that default when
/// the user's `glass.looks` entry of it edits its material (any field but the hyprglass 0.11
/// ones, or an `inherits`).
///
/// Mirrors hyprnux-shell's glass.lua generator (GlassLua.mjs's `roleMaterial`), whose file it
/// keeps byte for byte; `docs/glass-role-material-vectors.json` holds what the shell gives.
/// Pure; reads the embedded built-ins only when called.
pub fn default_role_material(
    config: &LooksConfig,
    look_name: &str,
    role: Role,
) -> Option<Material> {
    if matches!(role, Role::Menu | Role::Scrim) {
        return None;
    }
    if look_name != default_look_name(role_slot(role)?) {
        return None;
    }
    if config.looks.get(look_name).is_some_and(edits_material) {
        return None;
    }
    let materials: HashMap<String, Material> = merged_looks(config)
        .into_iter()
        .map(|(name, look)| (name, look.material))
        .collect();
    let (shared, dark, light) = flatten_material(&materials, look_name);
    let base = preset_model::hyprnux_role_material(role);
    Some(Material {
        shared: shared.late_fields().overlay(base.shared),
        inherits: None,
        dark: dark.late_fields().overlay(base.dark),
        light: light.late_fields().overlay(base.light),
    })
}

/// The fixed material of menus (dropdowns, pickers), in the dark or light theme. No setting
/// changes it.
pub fn menu_material(dark: bool) -> FlatMaterial {
    let materials = HashMap::from([("menu".to_string(), builtin_looks().menu.clone())]);
    flat_material(&materials, "menu", dark)
}

/// The `glass.dialog` entry of a `"glass"` section: the fields laid over the fixed dialog
/// material by [`dialog_material`]. `None` when the key is absent or `null`, and, with a warning
/// on stderr, when it is not an object; [`Material::from_json`] skips a bad field on its own.
/// Its `inherits` is not read. Pure.
pub fn dialog_override(glass: &Value) -> Option<Material> {
    let value = glass.get("dialog")?;
    let pruned = prune_nulls(value);
    match &pruned {
        Value::Null => None,
        Value::Object(_) => Some(Material {
            inherits: None,
            ..Material::from_json(&pruned)
        }),
        other => {
            eprintln!("hyprnux-ui: glass.dialog is not an object ({other}); ignoring it");
            None
        }
    }
}

/// The fixed material of a dialog panel that asks for it, in the dark or light theme: the
/// built-in `dialog` material of `looks.json` with `over` ([`dialog_override`]) laid over it
/// field by field, the shared, `dark` and `light` parts each over their own. Unlike the looks,
/// it belongs to no slot and no picker lists it.
pub fn dialog_material(over: Option<&Material>, dark: bool) -> FlatMaterial {
    let mut material = builtin_looks().dialog.clone();
    if let Some(over) = over {
        material.shared = over.shared.overlay(material.shared);
        material.dark = over.dark.overlay(material.dark);
        material.light = over.light.overlay(material.light);
    }
    let materials = HashMap::from([("dialog".to_string(), material)]);
    flat_material(&materials, "dialog", dark)
}

/// The material of a modal's dim veil, made from the look `flat` of the `small` slot: the
/// veil keeps what a veil is (blur, tint, opacity, brightness, contrast, saturation,
/// vibrancy, adaptive dim and boost) and loses the optics made for a small glass element.
///
/// Stretched over a whole window, those optics would be wide: the rim would bend the page
/// behind the dialog and split its colours. So every field that refracts, splits or rims the
/// image is zeroed: `refraction_strength`, `refraction_flow`, `refraction_spread`,
/// `lens_distortion`, `chromatic_aberration`, `edge_thickness`, `fresnel_strength`,
/// `specular_strength`, `bevel_strength` and `bevel_shadow`, and the compositor's edge lens,
/// active window light and frost: `edge_thickness_px`, `edge_height`, `fresnel_reflection`,
/// `focus_light` and `frost`. A zero `edge_thickness` also leaves the shader no rim to shade.
/// Pure; the other fields come through unchanged.
pub fn veil_material(flat: FlatMaterial) -> FlatMaterial {
    FlatMaterial {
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
    }
}

fn flat_material(materials: &HashMap<String, Material>, name: &str, dark: bool) -> FlatMaterial {
    let (shared, dark_fields, light_fields) = flatten_material(materials, name);
    let variant: MaterialFields = if dark { dark_fields } else { light_fields };
    finalize(fill_defaults(variant.overlay(shared), dark))
}

#[cfg(test)]
mod tests;
