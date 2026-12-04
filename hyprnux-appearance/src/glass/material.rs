//! [`Material`] — one complete set of hyprglass physics parameters (see this
//! crate's [`crate::glass`] module doc for the full vocabulary). Every field
//! name is the plugin's own `snake_case` config key
//! (the hyprglass Hyprland plugin's `src/PluginConfig.hpp`, its
//! `ConfigKeys`/`SPresetValues`), so a [`Material`] maps field-for-field onto
//! a `hyprglass.preset(name, {...})` Lua call the shell's `DesktopSync`
//! generates.
//!
//! Every field is optional — `None` means "not set here", resolved later
//! through the material's own `inherits` chain, then the plugin's hard-coded
//! theme defaults, into a [`crate::glass::FlatMaterial`]. Parsing is **tolerant per
//! field**: [`Material::from_json`] never fails outright — a field whose
//! JSON value has the wrong shape is simply dropped (with a one-line stderr
//! warning) rather than invalidating every other field in the same material,
//! the same convention [`crate::appearance::cascade`]'s `tolerant_value`
//! uses for `appearance.json`.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// A hyprglass color, packed exactly like the plugin's own `0xRRGGBBAA`
/// config values, serialized in JSON as an `"#RRGGBBAA"` string (never a
/// bare integer — the plugin's Lua config takes hex literals, but this
/// schema is JSON, where a hex string is unambiguous and diffable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlassColor(pub u32);

impl GlassColor {
    /// Packs 8-bit channels into `0xRRGGBBAA`.
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        GlassColor(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32))
    }

    /// Unpacks into 8-bit `(r, g, b, a)` channels.
    pub fn to_rgba8(self) -> (u8, u8, u8, u8) {
        let v = self.0;
        (
            ((v >> 24) & 0xFF) as u8,
            ((v >> 16) & 0xFF) as u8,
            ((v >> 8) & 0xFF) as u8,
            (v & 0xFF) as u8,
        )
    }

    /// Parses `"#RRGGBBAA"` (leading `#` optional), exactly 8 hex digits —
    /// `None` for anything else (wrong length, non-hex characters).
    pub fn parse_hex(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(s, 16).ok().map(GlassColor)
    }

    /// Formats as `"#RRGGBBAA"`, the inverse of [`Self::parse_hex`].
    pub fn to_hex_string(self) -> String {
        format!("#{:08X}", self.0)
    }
}

impl fmt::Display for GlassColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_hex_string())
    }
}

impl Serialize for GlassColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex_string())
    }
}

impl<'de> Deserialize<'de> for GlassColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        GlassColor::parse_hex(&s)
            .ok_or_else(|| serde::de::Error::custom(format!("not an #RRGGBBAA color: {s:?}")))
    }
}

/// Parses one JSON value into `Self`, or `None` if it isn't shaped right —
/// the per-field tolerance primitive every [`MaterialFields`] entry goes
/// through. Implemented for every field type this schema uses.
trait FromGlassJson: Sized {
    fn from_glass_json(value: &Value) -> Option<Self>;
    fn to_glass_json(self) -> Value;
}

impl FromGlassJson for f32 {
    fn from_glass_json(value: &Value) -> Option<Self> {
        value.as_f64().map(|f| f as f32)
    }
    fn to_glass_json(self) -> Value {
        // `serde_json::json!` on a NaN/infinite f32 panics; every field this
        // schema carries is a plain tunable, never expected to hold one, but
        // degrade to `0.0` rather than let a stray value take publishing
        // down with it.
        Value::from(if self.is_finite() { self as f64 } else { 0.0 })
    }
}

impl FromGlassJson for u32 {
    fn from_glass_json(value: &Value) -> Option<Self> {
        value.as_u64().and_then(|n| u32::try_from(n).ok())
    }
    fn to_glass_json(self) -> Value {
        Value::from(self)
    }
}

/// A switch: `true`/`false`, or the plugin's own `0`/`1` (any other whole
/// number counts as on). Written back as the plugin's `0`/`1`.
impl FromGlassJson for bool {
    fn from_glass_json(value: &Value) -> Option<Self> {
        value.as_bool().or_else(|| value.as_u64().map(|n| n != 0))
    }
    fn to_glass_json(self) -> Value {
        Value::from(u8::from(self))
    }
}

impl FromGlassJson for GlassColor {
    fn from_glass_json(value: &Value) -> Option<Self> {
        value.as_str().and_then(GlassColor::parse_hex)
    }
    fn to_glass_json(self) -> Value {
        Value::String(self.to_hex_string())
    }
}

fn tolerant_field<T: FromGlassJson>(map: &Map<String, Value>, key: &str) -> Option<T> {
    match map.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => match T::from_glass_json(value) {
            Some(t) => Some(t),
            None => {
                eprintln!(
                    "hyprnux-ui: glass material field '{key}' failed to parse ({value}); ignoring it"
                );
                None
            }
        },
    }
}

/// Generates [`MaterialFields`] plus its parse/overlay/emit helpers from one
/// field list, so the 38 hyprglass physics parameters are named exactly
/// once — see this module's doc for why every field is optional and every
/// key is the plugin's own `snake_case` name.
macro_rules! material_fields {
    ( $( $(#[$doc:meta])* $field:ident : $ty:ty => $key:literal ),+ $(,)? ) => {
        /// One material's physics parameters, every field optional — see
        /// this module's doc. Shared by [`Material::shared`]/`dark`/`light`.
        #[derive(Debug, Clone, Copy, Default, PartialEq)]
        pub struct MaterialFields {
            $( $(#[$doc])* pub $field: Option<$ty>, )+
        }

        impl MaterialFields {
            fn from_json_map(map: &Map<String, Value>) -> Self {
                Self { $( $field: tolerant_field::<$ty>(map, $key), )+ }
            }

            /// Leaf-level overlay: a field set on `self` wins; an unset one
            /// falls back to `base`'s value for that same field. Used both
            /// for the dark/light variant overlay and for flattening an
            /// `inherits` chain (child `.overlay(parent)`).
            pub(crate) fn overlay(self, base: Self) -> Self {
                Self { $( $field: self.$field.or(base.$field), )+ }
            }

            fn write_json(&self, map: &mut Map<String, Value>) {
                $( if let Some(v) = self.$field { map.insert($key.to_string(), v.to_glass_json()); } )+
            }
        }
    };
}

material_fields! {
    blur_strength: f32 => "blur_strength",
    blur_iterations: u32 => "blur_iterations",
    refraction_strength: f32 => "refraction_strength",
    refraction_flow: f32 => "refraction_flow",
    refraction_spread: f32 => "refraction_spread",
    chromatic_aberration: f32 => "chromatic_aberration",
    lens_distortion: f32 => "lens_distortion",
    fresnel_strength: f32 => "fresnel_strength",
    fresnel_tint: f32 => "fresnel_tint",
    fresnel_color: GlassColor => "fresnel_color",
    specular_strength: f32 => "specular_strength",
    /// Clockwise degrees from straight-up, plugin units are `0..360` (no
    /// negative sentinel — see this module's own doc and
    /// [`crate::glass::normalize_angle`]).
    specular_angle: f32 => "specular_angle",
    bevel_strength: f32 => "bevel_strength",
    bevel_size: f32 => "bevel_size",
    bevel_tint: f32 => "bevel_tint",
    bevel_color: GlassColor => "bevel_color",
    bevel_angle: f32 => "bevel_angle",
    bevel_shadow: f32 => "bevel_shadow",
    glass_opacity: f32 => "glass_opacity",
    /// Fraction of `min(width, height)` — same convention on both sides of
    /// the bridge (the same fraction feels different on a pill and on a
    /// window, but the numbers match; no conversion applies here).
    edge_thickness: f32 => "edge_thickness",
    tint_color: GlassColor => "tint_color",
    brightness: f32 => "brightness",
    contrast: f32 => "contrast",
    saturation: f32 => "saturation",
    vibrancy: f32 => "vibrancy",
    vibrancy_darkness: f32 => "vibrancy_darkness",
    adaptive_dim: f32 => "adaptive_dim",
    adaptive_boost: f32 => "adaptive_boost",
    self_sample: f32 => "self_sample",
    /// Fine still grain over the glass, the frosted look: `0` none, `1`
    /// strong (a usual span, not a limit).
    noise_strength: f32 => "noise_strength",
    /// X-ray: only the wallpaper shows through the glass, never the
    /// windows under it.
    xray: bool => "xray",
    /// The rim's width in logical pixels, `0` (off) leaving the relative
    /// `edge_thickness` in charge. `≥ 0`; the plugin caps it at half the
    /// surface's smaller side when drawing.
    edge_thickness_px: f32 => "edge_thickness_px",
    /// Height of the lens along the edges, in logical pixels: `0` keeps the
    /// soft edge, up to `500`.
    edge_height: f32 => "edge_height",
    /// How much the lensed edge reflects, `0..=1`; nothing while
    /// `edge_height` is `0`.
    fresnel_reflection: f32 => "fresnel_reflection",
    /// Light on the active window's glass, `0` (off) to `1`. Windows only.
    focus_light: f32 => "focus_light",
    /// That light's color: its alpha says how much it replaces white.
    focus_light_color: GlassColor => "focus_light_color",
    /// Frost behind windows, `0` (off) to `1`: the glass blurs further
    /// where other windows lie behind it. Windows only.
    frost: f32 => "frost",
    /// The extra blur of frosted glass, in `blur_strength` units, `0..=10`;
    /// nothing while `frost` is `0`.
    frost_blur: f32 => "frost_blur",
}

impl MaterialFields {
    /// Only the fields hyprglass 0.11 added (the edge lens, focus light and frost:
    /// `edge_thickness_px`, `edge_height`, `fresnel_reflection`, `focus_light`,
    /// `focus_light_color`, `frost`, `frost_blur`), every other one unset.
    pub(crate) fn late_fields(self) -> Self {
        MaterialFields {
            edge_thickness_px: self.edge_thickness_px,
            edge_height: self.edge_height,
            fresnel_reflection: self.fresnel_reflection,
            focus_light: self.focus_light,
            focus_light_color: self.focus_light_color,
            frost: self.frost,
            frost_blur: self.frost_blur,
            ..MaterialFields::default()
        }
    }

    /// Every field but those of [`Self::late_fields`], which are unset.
    pub(crate) fn without_late_fields(self) -> Self {
        MaterialFields {
            edge_thickness_px: None,
            edge_height: None,
            fresnel_reflection: None,
            focus_light: None,
            focus_light_color: None,
            frost: None,
            frost_blur: None,
            ..self
        }
    }
}

/// A named glass material: [`MaterialFields`] shared across both themes,
/// optional `dark`/`light` overrides (only the fields that actually differ
/// need setting — see [`crate::glass::looks`] for exactly how the overlay
/// happens), and an optional `inherits` (another material's name, flattened
/// depth ≤ 8, cycle-safe — see `flat::flatten_material`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Material {
    pub shared: MaterialFields,
    pub inherits: Option<String>,
    pub dark: MaterialFields,
    pub light: MaterialFields,
}

impl Material {
    /// Builds a [`Material`] from one JSON object, tolerantly: an object
    /// that isn't shaped right (not even an object) degrades to
    /// [`Material::default`] (every field unset) rather than erroring —
    /// this is what lets [`Material`]'s [`Deserialize`] impl below never
    /// fail, so a bad user look or material entry never takes its whole map
    /// down with it.
    pub fn from_json(value: &Value) -> Self {
        let Some(map) = value.as_object() else {
            return Material::default();
        };
        let shared = MaterialFields::from_json_map(map);
        let inherits = map
            .get("inherits")
            .and_then(Value::as_str)
            .map(str::to_string);
        let dark = map
            .get("dark")
            .and_then(Value::as_object)
            .map(MaterialFields::from_json_map)
            .unwrap_or_default();
        let light = map
            .get("light")
            .and_then(Value::as_object)
            .map(MaterialFields::from_json_map)
            .unwrap_or_default();
        Material {
            shared,
            inherits,
            dark,
            light,
        }
    }

    /// The inverse of [`Self::from_json`] — used by [`Serialize`] below.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        self.shared.write_json(&mut map);
        if let Some(inherits) = &self.inherits {
            map.insert("inherits".to_string(), Value::String(inherits.clone()));
        }
        if self.dark != MaterialFields::default() {
            let mut dark = Map::new();
            self.dark.write_json(&mut dark);
            map.insert("dark".to_string(), Value::Object(dark));
        }
        if self.light != MaterialFields::default() {
            let mut light = Map::new();
            self.light.write_json(&mut light);
            map.insert("light".to_string(), Value::Object(light));
        }
        Value::Object(map)
    }
}

impl Serialize for Material {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// Infallible — see [`Material::from_json`]'s doc. A malformed material
/// entry anywhere in `glass.materials` degrades to an all-unset
/// [`Material`] (which resolves to whatever it `inherits`, ultimately the
/// plugin's hard-coded defaults) rather than rejecting the whole map.
impl<'de> Deserialize<'de> for Material {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(Material::from_json(&value))
    }
}

/// What a glass surface *is* — not which app draws it (see
/// [`crate::glass`]'s module doc for the full "material vs. look vs.
/// role" vocabulary). Serialized lowercase, matching the plugin-facing
/// material/preset names this schema otherwise uses everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// App window background.
    Window,
    /// Shell bar, launcher, pop-outs, OSD.
    Panel,
    /// Notification popups.
    Notification,
    /// Glass controls inside a window (chrome capsule, action bar, glass
    /// buttons) — the compositor's single global `subsurfaces:preset`.
    Item,
    /// Dropdowns, pickers.
    Menu,
    /// The blurred veil behind a modal.
    Scrim,
    /// The modal panel itself.
    Dialog,
}

impl Role {
    /// Every role, in the order [`crate::glass`]'s docs list them —
    /// iterated by the role coverage tests.
    pub const ALL: [Role; 7] = [
        Role::Window,
        Role::Panel,
        Role::Notification,
        Role::Item,
        Role::Menu,
        Role::Scrim,
        Role::Dialog,
    ];

    /// The lowercase name this role serializes as — also its `roles` key in
    /// a preset-model `glass.presets.<name>`.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Window => "window",
            Role::Panel => "panel",
            Role::Notification => "notification",
            Role::Item => "item",
            Role::Menu => "menu",
            Role::Scrim => "scrim",
            Role::Dialog => "dialog",
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_color_round_trips_hex() {
        let c = GlassColor::from_rgba8(0x4a, 0x5b, 0x6f, 0x22);
        assert_eq!(c.to_hex_string(), "#4A5B6F22");
        assert_eq!(GlassColor::parse_hex("#4A5B6F22"), Some(c));
        assert_eq!(GlassColor::parse_hex("4a5b6f22"), Some(c));
    }

    #[test]
    fn glass_color_rejects_malformed_hex() {
        assert_eq!(GlassColor::parse_hex("#4A5B6F"), None); // too short
        assert_eq!(GlassColor::parse_hex("not-a-color"), None);
        assert_eq!(GlassColor::parse_hex("#4A5B6F2G"), None); // bad digit
    }

    #[test]
    fn material_from_json_parses_known_fields() {
        let m = Material::from_json(&serde_json::json!({
            "blur_strength": 1.4,
            "blur_iterations": 2,
            "tint_color": "#FFFFFF6A",
            "dark": {"brightness": 0.76},
            "light": {"brightness": 1.1},
            "inherits": "window",
        }));
        assert_eq!(m.shared.blur_strength, Some(1.4));
        assert_eq!(m.shared.blur_iterations, Some(2));
        assert_eq!(
            m.shared.tint_color,
            Some(GlassColor::parse_hex("#FFFFFF6A").unwrap())
        );
        assert_eq!(m.dark.brightness, Some(0.76));
        assert_eq!(m.light.brightness, Some(1.1));
        assert_eq!(m.inherits.as_deref(), Some("window"));
    }

    #[test]
    fn material_from_json_parses_edge_lens_focus_light_and_frost() {
        let m = Material::from_json(&serde_json::json!({
            "edge_thickness_px": 18,
            "edge_height": 24.5,
            "fresnel_reflection": 0.4,
            "focus_light": 0.6,
            "focus_light_color": "#FFD08040",
            "frost": 0.5,
            "dark": {"frost_blur": 4.5},
        }));
        assert_eq!(m.shared.edge_thickness_px, Some(18.0));
        assert_eq!(m.shared.edge_height, Some(24.5));
        assert_eq!(m.shared.fresnel_reflection, Some(0.4));
        assert_eq!(m.shared.focus_light, Some(0.6));
        assert_eq!(m.shared.focus_light_color, Some(GlassColor(0xFFD0_8040)));
        assert_eq!(m.shared.frost, Some(0.5));
        assert_eq!(m.dark.frost_blur, Some(4.5));
        assert_eq!(Material::from_json(&serde_json::to_value(&m).unwrap()), m);
    }

    /// A field with the wrong JSON shape degrades to `None` for that field
    /// only — every sibling field in the same object still parses.
    #[test]
    fn material_from_json_is_tolerant_per_field() {
        let m = Material::from_json(&serde_json::json!({
            "blur_strength": "not a number",
            "blur_iterations": 2,
            "tint_color": "not a color",
            "specular_strength": 0.3,
        }));
        assert_eq!(m.shared.blur_strength, None);
        assert_eq!(m.shared.blur_iterations, Some(2));
        assert_eq!(m.shared.tint_color, None);
        assert_eq!(m.shared.specular_strength, Some(0.3));
    }

    #[test]
    fn material_from_json_tolerates_non_object() {
        assert_eq!(
            Material::from_json(&serde_json::json!("nope")),
            Material::default()
        );
        assert_eq!(
            Material::from_json(&serde_json::json!(null)),
            Material::default()
        );
    }

    #[test]
    fn material_round_trips_through_json() {
        let m = Material::from_json(&serde_json::json!({
            "blur_strength": 1.4,
            "tint_color": "#FFFFFF6A",
            "dark": {"brightness": 0.76},
        }));
        let json = serde_json::to_value(&m).unwrap();
        let back = Material::from_json(&json);
        assert_eq!(m, back);
    }

    #[test]
    fn overlay_prefers_self_over_base() {
        let a = MaterialFields {
            blur_strength: Some(1.0),
            ..Default::default()
        };
        let b = MaterialFields {
            blur_strength: Some(2.0),
            contrast: Some(1.0),
            ..Default::default()
        };
        let merged = a.overlay(b);
        assert_eq!(merged.blur_strength, Some(1.0));
        assert_eq!(merged.contrast, Some(1.0));
    }

    #[test]
    fn role_serializes_lowercase_and_round_trips() {
        for role in Role::ALL {
            let json = serde_json::to_value(role).unwrap();
            assert_eq!(json, role.as_str());
            assert_eq!(serde_json::from_value::<Role>(json).unwrap(), role);
        }
    }
}
