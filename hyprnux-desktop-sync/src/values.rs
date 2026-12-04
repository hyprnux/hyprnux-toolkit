//! The values contract: one fully resolved model of the Hyprnux
//! appearance that every third-party output is rendered from — GTK4 and GTK3
//! `hyprnux.css`, the Qt
//! style's `qt-style.json`, and the accent Zen gets.
//!
//! The shape is the one `docs/third-party-theming.md` gives in
//! "What is the values file?": 29 color
//! keys for the dark **and** the light mode at once, the glass switch, the
//! pinned mode, the Qt opaque exceptions, the three radii, the secondary
//! button style and the raised button's paint. The colors are
//! the ones every `hyprnux-ui` app renders:
//! [`SemanticColors::resolve_for`] for the accents, text, borders, overlays,
//! status and window chrome, and `hyprnux_appearance::surface` for the five
//! surface tiers (the glass tint at each tier's alpha, or the opaque floors).
//!
//! [`ThemeValues::to_json_string`] is the file format itself (the Qt style
//! watches it, the GTK theme's `sync-defaults.py` derives its built-in
//! defaults from the `--theme-values` output): `#RRGGBBAA` colors, the key
//! order of `sync-defaults.py`'s `KEYS`, and the bytes Python's
//! `json.dumps(indent=2)` writes for this shape.

use serde_json::Value;

use hyprnux_appearance::appearance::cascade::deserialize_tolerant;
use hyprnux_appearance::appearance::palette::Palette;
use hyprnux_appearance::appearance::{
    BackgroundMode, ChromeStyle, LiquidPresetName, SecondaryButtonStyle, HANDLE_BAR_ALPHA,
};
use hyprnux_appearance::button::raised_button;
use hyprnux_appearance::color::semantic::SemanticColors;
use hyprnux_appearance::color::Rgba;
use hyprnux_appearance::radii::Radii;
use hyprnux_appearance::surface::{tier_alpha, tier_tint, Material, SolidBackground, SurfaceTier};

/// The contract's `version`.
pub const VALUES_VERSION: u32 = 1;

/// Declares [`ValueColors`] and its [`ValueColors::entries`] from one list,
/// so the field order (the contract's key order) exists exactly once.
macro_rules! value_colors {
    ($($field:ident => $key:literal),+ $(,)?) => {
        /// The contract's 29 colors for one mode.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct ValueColors {
            $(pub $field: Rgba,)+
        }

        impl ValueColors {
            /// The number of color keys.
            pub const COUNT: usize = [$($key),+].len();

            /// The (camelCase contract key, color) pairs in the contract's
            /// order (`sync-defaults.py`'s `KEYS`). Every writer iterates
            /// this; nothing else lists the keys.
            pub fn entries(&self) -> [(&'static str, Rgba); Self::COUNT] {
                [$(($key, self.$field)),+]
            }
        }
    };
}

value_colors! {
    accent => "accent",
    accent_strong => "accentStrong",
    accent_glyph_fill => "accentGlyphFill",
    accent_container => "accentContainer",
    on_accent => "onAccent",
    text_primary => "textPrimary",
    text_secondary => "textSecondary",
    text_tertiary => "textTertiary",
    text_disabled => "textDisabled",
    border_subtle => "borderSubtle",
    border_emphasis => "borderEmphasis",
    border_focus => "borderFocus",
    hover => "hover",
    pressed => "pressed",
    toggle_off => "toggleOff",
    success => "success",
    warning => "warning",
    danger => "danger",
    surface_base => "surfaceBase",
    surface_thin => "surfaceThin",
    surface_regular => "surfaceRegular",
    surface_thick => "surfaceThick",
    surface_popup => "surfacePopup",
    chrome_close => "chromeClose",
    chrome_float => "chromeFloat",
    chrome_fullscreen => "chromeFullscreen",
    chrome_idle => "chromeIdle",
    controls_idle => "controlsIdle",
    controls_handle => "controlsHandle",
}

/// The three corner radii, px, roundness already applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValueRadii {
    pub small: u32,
    pub medium: u32,
    pub large: u32,
}

/// `appearance.json`'s `secondaryButtonStyle` as the GTK theme and the Qt style
/// draw it. `glass` is drawn raised: outside the hyprnux-ui apps, no button gets
/// the compositor's glass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondaryButton {
    Flat,
    Raised,
}

impl SecondaryButton {
    fn from_style(style: SecondaryButtonStyle) -> Self {
        match style {
            SecondaryButtonStyle::Flat => Self::Flat,
            SecondaryButtonStyle::Raised | SecondaryButtonStyle::Glass => Self::Raised,
        }
    }

    /// The contract's spelling: `"flat"` or `"raised"`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Raised => "raised",
        }
    }
}

/// The raised secondary button of one mode, every state resolved the way hyprnux-ui draws it
/// (`hyprnux_appearance::button::raised_button`): a pill of `fill` with a 1px `edge`, over a
/// black drop shadow. Lengths are logical px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaisedButtonValues {
    pub fill: Rgba,
    pub fill_hover: Rgba,
    pub fill_pressed: Rgba,
    pub fill_disabled: Rgba,
    pub edge: Rgba,
    pub shadow: Rgba,
    pub shadow_pressed: Rgba,
    pub shadow_offset_y: f32,
    pub shadow_offset_y_pressed: f32,
    pub shadow_blur: f32,
}

impl RaisedButtonValues {
    /// From the button's surface tier color (`surface_regular` in dark mode, `surface_thin` in
    /// light mode, as the contract's own `surface*` keys resolve it).
    fn resolve(dark: bool, surface: impl Fn(SurfaceTier) -> Rgba) -> Self {
        let spec = raised_button(dark);
        let white = Rgba::from_rgb(1.0, 1.0, 1.0);
        let black = Rgba::from_rgb(0.0, 0.0, 0.0);
        let tier = surface(spec.fill);
        // The lift keeps the tier's alpha: a lighter glass, not an opaque one.
        let fill = mix(tier, Rgba { a: tier.a, ..white }, spec.lift);
        // Away from the page: toward white in dark mode, toward black in light mode.
        let away = if dark { white } else { black };
        let shadow = Rgba {
            a: spec.shadow.alpha,
            ..black
        };
        Self {
            fill,
            fill_hover: mix(fill, away, spec.hover_mix),
            fill_pressed: mix(fill, black, spec.pressed_mix),
            fill_disabled: Rgba {
                a: fill.a * spec.disabled_alpha,
                ..fill
            },
            edge: Rgba {
                a: spec.border_alpha,
                ..away
            },
            shadow,
            shadow_pressed: Rgba {
                a: shadow.a * spec.pressed_shadow_scale,
                ..shadow
            },
            shadow_offset_y: spec.shadow.offset_y,
            shadow_offset_y_pressed: spec.shadow.offset_y * spec.pressed_shadow_scale,
            shadow_blur: spec.shadow.blur,
        }
    }

    /// The `raisedButton.<mode>` object's entries, in the contract's key order.
    pub fn colors(&self) -> [(&'static str, Rgba); 7] {
        [
            ("fill", self.fill),
            ("fillHover", self.fill_hover),
            ("fillPressed", self.fill_pressed),
            ("fillDisabled", self.fill_disabled),
            ("edge", self.edge),
            ("shadow", self.shadow),
            ("shadowPressed", self.shadow_pressed),
        ]
    }
}

/// hyprnux-ui's `mix`: every channel, alpha included, `t` of the way from `a` to `b`.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// The whole contract, both modes at once.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeValues {
    /// `true`: the `surface*` keys carry the glass tint at each tier's alpha.
    /// `false`: they carry the opaque floors.
    pub glass: bool,
    /// `appearance.json`'s `reduceMotion`: the Qt style makes transitions
    /// instant, and [`crate::colors`] turns GTK's animations off.
    pub reduce_motion: bool,
    /// How ordinary (not suggested) buttons are drawn.
    pub secondary_button: SecondaryButton,
    /// `appearance.json`'s `showWindowTitle`: off, the title of the bar GTK
    /// draws on windows without a header bar of their own is hidden, like the
    /// title of Hyprnux's own apps.
    pub window_title: bool,
    /// `None` (JSON `null`) follows the system color scheme.
    pub mode: Option<bool>,
    /// Qt app ids whose top-levels stay opaque. No `appearance.json` key
    /// feeds it: [`ThemeValues::resolve`] always leaves it empty.
    pub exceptions: Vec<String>,
    pub radii: ValueRadii,
    pub dark: ValueColors,
    pub light: ValueColors,
    /// The raised secondary button, both modes. Always resolved; drawn only when
    /// `secondary_button` is `Raised`.
    pub raised_dark: RaisedButtonValues,
    pub raised_light: RaisedButtonValues,
}

impl ThemeValues {
    /// Resolves the contract from the effective `appearance.json`, an
    /// optional wallpaper palette, and whether the compositor gives windows
    /// glass. Pure and tolerant, like every resolver in this crate.
    pub fn resolve(appearance: &Value, palette: Option<&Palette>, glass_capable: bool) -> Self {
        let parsed = deserialize_tolerant(appearance.clone());

        // A "Solid color" background's alpha overrides every tier, so its
        // intensity never matters; Frosted is the shipped preset.
        let intensity = match &parsed.background {
            BackgroundMode::LiquidPreset { preset } => *preset,
            BackgroundMode::Custom { .. } => LiquidPresetName::Frosted,
        };
        let material = Material::resolve(
            glass_capable,
            parsed.reduce_transparency,
            parsed.increase_contrast,
            intensity,
        );
        let solid = SolidBackground::from_mode(&parsed.background);

        // A surface tier's color: its tint at its alpha.
        let surface_at = |tier: SurfaceTier, dark: bool| {
            let tint = tier_tint(tier, dark, solid.as_ref());
            Rgba {
                a: tier_alpha(
                    tier,
                    material,
                    dark,
                    parsed.increase_contrast,
                    solid.as_ref(),
                ),
                ..tint
            }
        };
        let mode_colors = |dark: bool| {
            let semantic = SemanticColors::for_appearance(&parsed, dark, palette);
            let surface = |tier: SurfaceTier| surface_at(tier, dark);
            // The window controls' style, as two colors a theme
            // draws its buttons with: the dots at rest (`chromeIdle`, gone
            // for the handle until hovered) and the handle's bar (gone for
            // every other style). hyprnux-ui's handle bar: `textSecondary`
            // at `HANDLE_BAR_ALPHA`.
            let handle = parsed.window_controls_style == ChromeStyle::Handle;
            let controls_idle = Rgba {
                a: if handle { 0.0 } else { semantic.chrome_idle.a },
                ..semantic.chrome_idle
            };
            let controls_handle = Rgba {
                a: if handle { HANDLE_BAR_ALPHA } else { 0.0 },
                ..semantic.text_secondary
            };
            ValueColors {
                accent: semantic.accent,
                accent_strong: semantic.accent_strong,
                accent_glyph_fill: semantic.accent_glyph_fill,
                accent_container: semantic.accent_container,
                on_accent: semantic.text_on_accent,
                text_primary: semantic.text_primary,
                text_secondary: semantic.text_secondary,
                text_tertiary: semantic.text_tertiary,
                text_disabled: semantic.text_disabled,
                border_subtle: semantic.border_subtle,
                border_emphasis: semantic.border_emphasis,
                border_focus: semantic.border_focus,
                hover: semantic.hover_overlay,
                pressed: semantic.pressed_overlay,
                toggle_off: semantic.toggle_track_off,
                success: semantic.success,
                warning: semantic.warning,
                danger: semantic.danger,
                surface_base: surface(SurfaceTier::Base),
                surface_thin: surface(SurfaceTier::Thin),
                surface_regular: surface(SurfaceTier::Regular),
                surface_thick: surface(SurfaceTier::Thick),
                surface_popup: Rgba {
                    a: 1.0,
                    ..tier_tint(SurfaceTier::Thick, dark, solid.as_ref())
                },
                chrome_close: semantic.chrome_close,
                chrome_float: semantic.chrome_float,
                chrome_fullscreen: semantic.chrome_fullscreen,
                chrome_idle: semantic.chrome_idle,
                controls_idle,
                controls_handle,
            }
        };

        let radii = Radii::scaled(parsed.roundness);
        Self {
            glass: matches!(material, Material::Glass(_)),
            reduce_motion: parsed.reduce_motion,
            secondary_button: SecondaryButton::from_style(parsed.secondary_button_style),
            window_title: parsed.show_window_title,
            mode: None,
            exceptions: Vec::new(),
            radii: ValueRadii {
                small: radii.small.round() as u32,
                medium: radii.medium.round() as u32,
                large: radii.large.round() as u32,
            },
            dark: mode_colors(true),
            light: mode_colors(false),
            raised_dark: RaisedButtonValues::resolve(true, |tier| surface_at(tier, true)),
            raised_light: RaisedButtonValues::resolve(false, |tier| surface_at(tier, false)),
        }
    }

    /// The colors of one mode.
    pub fn colors(&self, dark: bool) -> &ValueColors {
        if dark {
            &self.dark
        } else {
            &self.light
        }
    }

    /// The contract JSON: `version`, `glass`, `reduceMotion`, `secondaryButton`, `windowTitle`, `mode`, `exceptions`,
    /// `radii{small,medium,large}`, `colors{dark,light}`, `raisedButton{dark,light}`, 2-space indent, a
    /// final newline — the bytes of Python's `json.dumps(doc, indent=2) +
    /// "\n"` for this shape (`serde_json::Map` would sort the keys).
    pub fn to_json_string(&self) -> String {
        self.render_json(None)
    }

    /// The contract JSON as the Qt style's `qt-style.json` carries it: the
    /// [`Self::to_json_string`] bytes plus `"systemMode": "dark"|"light"`
    /// right after `mode`, the desktop's resolved mode for this apply. `mode`
    /// stays the user's pin and wins over it; the Qt 5 build, which cannot
    /// ask Qt for the system color scheme, reads `systemMode` instead.
    pub fn to_qt_style_json(&self, dark: bool) -> String {
        self.render_json(Some(dark))
    }

    /// [`Self::to_json_string`], with a `systemMode` line after `mode` when
    /// `system_mode` is `Some`.
    fn render_json(&self, system_mode: Option<bool>) -> String {
        let json_str = |s: &str| serde_json::to_string(s).expect("a string is always JSON");
        let mode_name = |dark: bool| if dark { "\"dark\"" } else { "\"light\"" };
        let mode = match self.mode {
            None => "null".to_string(),
            Some(dark) => mode_name(dark).to_string(),
        };
        let system_mode = match system_mode {
            None => String::new(),
            Some(dark) => format!("\n  \"systemMode\": {},", mode_name(dark)),
        };
        let exceptions = if self.exceptions.is_empty() {
            "[]".to_string()
        } else {
            let items: Vec<String> = self
                .exceptions
                .iter()
                .map(|e| format!("    {}", json_str(e)))
                .collect();
            format!("[\n{}\n  ]", items.join(",\n"))
        };
        let colors = |c: &ValueColors| {
            c.entries()
                .iter()
                .map(|(key, color)| format!("      \"{key}\": \"{}\"", hex8(*color)))
                .collect::<Vec<_>>()
                .join(",\n")
        };

        let raised = |r: &RaisedButtonValues| {
            let mut lines: Vec<String> = r
                .colors()
                .iter()
                .map(|(key, color)| format!("      \"{key}\": \"{}\"", hex8(*color)))
                .collect();
            lines.push(format!("      \"shadowOffsetY\": {}", r.shadow_offset_y));
            lines.push(format!(
                "      \"shadowOffsetYPressed\": {}",
                r.shadow_offset_y_pressed
            ));
            lines.push(format!("      \"shadowBlur\": {}", r.shadow_blur));
            lines.join(",\n")
        };

        format!(
            "{{\n  \"version\": {VALUES_VERSION},\n  \"glass\": {},\n  \"reduceMotion\": {},\n  \
             \"secondaryButton\": \"{}\",\n  \"windowTitle\": {},\n  \"mode\": {mode},{system_mode}\n  \"exceptions\": {exceptions},\n  \"radii\": {{\n    \"small\": {},\n    \
             \"medium\": {},\n    \"large\": {}\n  }},\n  \"colors\": {{\n    \"dark\": {{\n{}\n    }},\n    \
             \"light\": {{\n{}\n    }}\n  }},\n  \"raisedButton\": {{\n    \"dark\": {{\n{}\n    }},\n    \
             \"light\": {{\n{}\n    }}\n  }}\n}}\n",
            self.glass,
            self.reduce_motion,
            self.secondary_button.as_str(),
            self.window_title,
            self.radii.small,
            self.radii.medium,
            self.radii.large,
            colors(&self.dark),
            colors(&self.light),
            raised(&self.raised_dark),
            raised(&self.raised_light),
        )
    }
}

/// One color channel as a byte: `(v.clamp(0,1) * 255).round()` — the same
/// as `sync-defaults.py`'s `byte()`.
pub(crate) fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A color's four bytes, `[r, g, b, a]`.
pub(crate) fn bytes(c: Rgba) -> [u8; 4] {
    [byte(c.r), byte(c.g), byte(c.b), byte(c.a)]
}

/// `#RRGGBBAA`, uppercase — the contract's color format.
pub(crate) fn hex8(c: Rgba) -> String {
    let [r, g, b, a] = bytes(c);
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn resolve(appearance: Value) -> ThemeValues {
        ThemeValues::resolve(&appearance, None, true)
    }

    fn json_of(values: &ThemeValues) -> Value {
        serde_json::from_str(&values.to_json_string()).expect("valid JSON")
    }

    /// The handle shows its bar and hides the dots at rest; every
    /// other style the other way round.
    #[test]
    fn window_control_colors_follow_the_style() {
        let handle = resolve(json!({}));
        assert_eq!(handle.dark.controls_idle.a, 0.0);
        assert_eq!(handle.dark.controls_handle.a, HANDLE_BAR_ALPHA);
        assert_eq!(
            Rgba {
                a: 1.0,
                ..handle.dark.controls_idle
            },
            Rgba {
                a: 1.0,
                ..handle.dark.chrome_idle
            }
        );
        for style in ["dots", "menu", "none"] {
            let other = resolve(json!({"windowControlsStyle": style}));
            assert_eq!(
                other.light.controls_idle, other.light.chrome_idle,
                "{style}"
            );
            assert_eq!(other.light.controls_handle.a, 0.0, "{style}");
        }
    }

    #[test]
    fn json_shape_and_key_order_match_the_contract() {
        let text = resolve(json!({})).to_json_string();
        assert!(text.starts_with(
            "{\n  \"version\": 1,\n  \"glass\": true,\n  \"reduceMotion\": false,\n  \
             \"secondaryButton\": \"flat\",\n  \"windowTitle\": false,\n  \"mode\": null,\n  \"exceptions\": [],\n  \
             \"radii\": {\n    \"small\": 8,\n    \"medium\": 12,\n    \"large\": 16\n  },\n  \
             \"colors\": {\n    \"dark\": {\n      \"accent\": \"#"
        ));
        assert!(text.ends_with("\n    }\n  }\n}\n"));
        let value = json_of(&resolve(json!({})));
        for mode in ["dark", "light"] {
            let colors = value["colors"][mode].as_object().expect("mode object");
            assert_eq!(colors.len(), 29);
            for (_, v) in colors {
                let s = v.as_str().expect("string");
                assert_eq!(s.len(), 9);
                assert!(s[1..]
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_lowercase()));
            }
        }
        // The file lists the keys in `entries()`'s order.
        let dark = &text[text.find("\"dark\"").unwrap()..text.find("\"light\"").unwrap()];
        let mut at = 0;
        for (key, _) in resolve(json!({})).dark.entries() {
            let found = dark[at..]
                .find(&format!("\"{key}\""))
                .expect("key in order");
            at += found;
        }
    }

    #[test]
    fn reduce_motion_follows_the_appearance() {
        assert_eq!(json_of(&resolve(json!({})))["reduceMotion"], json!(false));
        assert_eq!(
            json_of(&resolve(json!({"reduceMotion": true})))["reduceMotion"],
            json!(true)
        );
    }

    /// Flat by default and for anything unknown, raised for raised and glass.
    #[test]
    fn window_title_follows_the_appearance() {
        let at = |v| json_of(&resolve(v))["windowTitle"].clone();
        assert_eq!(at(json!({})), json!(false));
        assert_eq!(at(json!({"showWindowTitle": true})), json!(true));
        assert_eq!(at(json!({"showWindowTitle": "yes"})), json!(false));
    }

    #[test]
    fn secondary_button_follows_the_appearance() {
        let at = |v| json_of(&resolve(v))["secondaryButton"].clone();
        assert_eq!(at(json!({})), json!("flat"));
        assert_eq!(at(json!({"secondaryButtonStyle": "flat"})), json!("flat"));
        assert_eq!(
            at(json!({"secondaryButtonStyle": "raised"})),
            json!("raised")
        );
        assert_eq!(
            at(json!({"secondaryButtonStyle": "glass"})),
            json!("raised")
        );
        assert_eq!(at(json!({"secondaryButtonStyle": "shiny"})), json!("flat"));
    }

    #[test]
    fn exceptions_and_mode_render_like_json_dumps() {
        let mut values = resolve(json!({}));
        values.mode = Some(true);
        values.exceptions = vec!["a".to_string(), "b c".to_string()];
        let text = values.to_json_string();
        assert!(text.contains(
            "  \"mode\": \"dark\",\n  \"exceptions\": [\n    \"a\",\n    \"b c\"\n  ],\n"
        ));
        assert_eq!(json_of(&values)["exceptions"], json!(["a", "b c"]));
    }

    /// qt-style.json carries the resolved mode as `systemMode`, right after
    /// the user's pin, and is otherwise the contract byte for byte.
    #[test]
    fn qt_style_json_inserts_the_system_mode_after_mode() {
        let values = resolve(json!({}));
        for (dark, name) in [(true, "dark"), (false, "light")] {
            let text = values.to_qt_style_json(dark);
            let line = format!("\n  \"systemMode\": \"{name}\",");
            assert!(text.contains(&format!("  \"mode\": null,{line}\n  \"exceptions\": [],\n")));
            assert_eq!(text.replacen(&line, "", 1), values.to_json_string());
            assert_eq!(json_of_text(&text)["systemMode"], json!(name));
        }
        assert!(!values.to_json_string().contains("systemMode"));
    }

    fn json_of_text(text: &str) -> Value {
        serde_json::from_str(text).expect("valid JSON")
    }

    #[test]
    fn default_glass_surfaces_are_the_frosted_tints() {
        let values = resolve(json!({}));
        assert!(values.glass);
        // Dark Frosted: tint (0.08, 0.08, 0.14) at .38/.28/.48/.70, popup opaque.
        assert_eq!(hex8(values.dark.surface_base), "#14142461");
        assert_eq!(hex8(values.dark.surface_thin), "#14142447");
        assert_eq!(hex8(values.dark.surface_regular), "#1414247A");
        assert_eq!(hex8(values.dark.surface_thick), "#141424B3");
        assert_eq!(hex8(values.dark.surface_popup), "#141424FF");
    }

    #[test]
    fn glass_off_writes_the_opaque_floors() {
        for appearance in [
            json!({"reduceTransparency": true}),
            json!({"increaseContrast": true}),
        ] {
            let values = resolve(appearance);
            assert!(!values.glass);
        }
        let values = ThemeValues::resolve(&json!({}), None, false);
        assert!(!values.glass);
        let alpha = |c: Rgba| bytes(c)[3];
        // Base 1.0, Thin .72/.82, Regular .86/.90, Thick .94/.95 (dark/light).
        assert_eq!(alpha(values.dark.surface_base), 255);
        assert_eq!(alpha(values.light.surface_base), 255);
        assert_eq!(alpha(values.dark.surface_thin), byte(0.72));
        assert_eq!(alpha(values.light.surface_thin), byte(0.82));
        assert_eq!(alpha(values.dark.surface_regular), byte(0.86));
        assert_eq!(alpha(values.light.surface_regular), byte(0.90));
        assert_eq!(alpha(values.dark.surface_thick), byte(0.94));
        assert_eq!(alpha(values.light.surface_thick), byte(0.95));
        assert_eq!(alpha(values.dark.surface_popup), 255);
    }

    #[test]
    fn a_solid_color_steps_the_tiers_and_sets_one_alpha() {
        let values = resolve(json!({
            "background": {"mode": "custom", "color": "#2A3F5F", "alpha": 0.9}
        }));
        assert!(values.glass);
        let d = &values.dark;
        assert_eq!(bytes(d.surface_base)[..3], [0x2A, 0x3F, 0x5F]);
        for c in [
            d.surface_base,
            d.surface_thin,
            d.surface_regular,
            d.surface_thick,
        ] {
            assert_eq!(bytes(c)[3], byte(0.9));
        }
        // Each tier above Base steps toward white in dark, black in light.
        assert!(d.surface_thin.r > d.surface_base.r);
        assert!(d.surface_thick.r > d.surface_regular.r);
        let l = &values.light;
        assert!(l.surface_thick.r < l.surface_base.r);
        assert_eq!(bytes(d.surface_popup)[3], 255);
        assert_eq!(d.surface_popup.r, d.surface_thick.r);
    }

    #[test]
    fn a_pastel_accent_gets_a_darker_glyph_fill() {
        let values = resolve(json!({"accentColor": "#F4B6C2"}));
        let dark = &values.dark;
        assert_eq!(hex8(dark.accent), "#F4B6C2FF");
        assert!(
            dark.accent_glyph_fill.r < dark.accent.r,
            "the glyph fill darkens until white marks reach 3:1"
        );
        assert_ne!(dark.accent_glyph_fill, dark.accent);
    }

    #[test]
    fn roundness_scales_the_radii() {
        let half = resolve(json!({"roundness": 0.5}));
        assert_eq!(
            half.radii,
            ValueRadii {
                small: 4,
                medium: 6,
                large: 8
            }
        );
        let square = resolve(json!({"roundness": 0.0}));
        assert_eq!(square.radii.large, 0);
        let huge = resolve(json!({"roundness": 9.0}));
        assert_eq!(huge.radii.large, 24);
    }

    #[test]
    fn mode_is_null_and_exceptions_are_empty_today() {
        let values = resolve(json!({}));
        assert_eq!(values.mode, None);
        assert!(values.exceptions.is_empty());
    }

    #[test]
    fn every_key_is_resolved_for_both_modes() {
        let values = resolve(json!({}));
        assert_eq!(values.colors(true), &values.dark);
        assert_eq!(values.colors(false), &values.light);
        assert_ne!(values.dark.text_primary, values.light.text_primary);
    }

    #[test]
    fn hex8_matches_the_byte_rounding_of_sync_defaults() {
        assert_eq!(
            hex8(Rgba {
                r: 1.0,
                g: 0.0,
                b: 0.5,
                a: 0.06
            }),
            "#FF00800F"
        );
        assert_eq!(
            hex8(Rgba {
                r: 2.0,
                g: -1.0,
                b: 0.0,
                a: 1.0
            }),
            "#FF0000FF"
        );
    }
}
