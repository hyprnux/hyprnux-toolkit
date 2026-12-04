//! Icon/cursor theme and window-shape resolution: the
//! non-font appearance keys [`crate::ops::generate`] turns into icon/cursor
//! ops (`target: "icons"`/`"cursor"`) and window-shape ops
//! (`target: "shape"`, plus `decoration.rounding` in `desktop.lua`).
//!
//! Mirrors [`crate::fonts`]'s own conventions: every key is read on its own,
//! tolerating a missing/malformed value by falling back to that key's own
//! default without affecting sibling keys (see this crate's README).

use serde_json::Value;

use hyprnux_appearance::appearance::{
    gtk_decoration_layout, ChromeStyle, ChromeVisibility, WindowControlsSide,
};
use hyprnux_appearance::radii::Radii;

use crate::fonts::{is_usable_family, tolerant, tolerant_string};

/// The icon theme with no choice made (hatter-icon-theme). It has no dark
/// variant: it is used as is in both modes.
pub(crate) const DEFAULT_ICON_THEME: &str = "Hatter";
/// Icon themes that ship their dark variant as a separate theme folder:
/// `(theme, dark variant)`. In dark mode a theme listed here is replaced by
/// its variant; any other theme (the default Hatter included) is kept as is,
/// since naming a missing `<theme>-Dark` would make GTK fall back to Adwaita.
const DARK_ICON_VARIANTS: &[(&str, &str)] = &[("Papirus", "Papirus-Dark")];
/// The cursor with no choice made: Hyprnux's own, which follows the mode.
pub(crate) const DEFAULT_CURSOR_THEME: &str = FOLLOWING_CURSOR_THEME;
/// The cursor theme name that follows the mode (hyprnux-cursors).
const FOLLOWING_CURSOR_THEME: &str = "Hyprnux";
const DEFAULT_CURSOR_SIZE: f32 = 24.0;
const DEFAULT_ROUNDNESS: f32 = 1.0;

/// Every non-font desktop value this generator resolves: icon/cursor theme
/// and size, and the window-shape values derived from `roundness`/
/// `windowControls`. Exposed as public API (unlike the crate-private
/// [`crate::fonts::ResolvedFonts`]) so a caller can reuse `window_radius`
/// without re-deriving it from `appearance.json` a second time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDesktop {
    /// `iconTheme`, sanitized like a font family. When `dark == Some(true)`
    /// a theme with a known dark variant (`DARK_ICON_VARIANTS`: exactly
    /// `"Papirus"` → `"Papirus-Dark"`) is swapped for it; any other name,
    /// the default `"Hatter"` included, is never swapped.
    pub icon_theme: String,
    /// `cursorTheme`, sanitized like a font family. Exactly `"Hyprnux"`
    /// follows the mode: `"Hyprnux-White"` when `dark == Some(true)`,
    /// `"Hyprnux-Black"` when `Some(false)`, unchanged when `None`. Any
    /// other name is never swapped.
    pub cursor_theme: String,
    /// `cursorSize`, rounded then clamped `16..=64`.
    pub cursor_size: u32,
    /// `Radii::scaled(roundness).large`, rounded — the scale every
    /// `hyprnux-ui` app and the values contract's `radii.large` use
    /// (`hyprnux-appearance`), `roundness` clamped `0.0..=1.5`.
    pub window_radius: u32,
    /// GTK/GNOME decoration-layout text from `windowControls`,
    /// `windowControlsStyle` and `windowControlsSide` — see
    /// `hyprnux_appearance::appearance::gtk_decoration_layout`.
    /// Each key falls back to its own default on its own.
    pub decoration_layout: String,
    /// Whether GTK3 windows without a header bar draw their own title bar
    /// (hyprnux-appmenu's `gtk3_titlebars`): only when it has something to
    /// show, its buttons (`windowControls` `always` with a style other than
    /// None) or its title (`showWindowTitle`). `auto` (floating only) counts
    /// as hidden: GTK3 picks its bar once, when the window is created, and
    /// Hyprland tells every window it is maximized and tiled, so a floating
    /// window cannot be told apart.
    pub gtk3_titlebars: bool,
    /// `reduceMotion` exactly `true`: `desktop.lua`'s motion block
    /// turns Hyprland's animations off. Anything else, `false`.
    pub reduce_motion: bool,
}

impl ResolvedDesktop {
    /// Reads and resolves every key from the effective `appearance.json`
    /// plus this apply's dark/light answer (`dark`, `None` when the caller
    /// isn't touching theme at all — see [`crate::ops::generate`]'s doc).
    /// Pure and tolerant, same contract as
    /// [`crate::fonts::ResolvedFonts::resolve`]: never panics, falls back
    /// field by field.
    pub fn resolve(appearance: &Value, dark: Option<bool>) -> Self {
        let obj = appearance.as_object();
        let get = |key: &str| obj.and_then(|map| map.get(key));

        let icon_theme = icon_for_mode(
            resolve_theme_name(get("iconTheme"), DEFAULT_ICON_THEME),
            dark,
        );

        let cursor_theme = following_mode(
            resolve_theme_name(get("cursorTheme"), DEFAULT_CURSOR_THEME),
            dark,
        );

        let cursor_size = tolerant::<f32>(get("cursorSize"), DEFAULT_CURSOR_SIZE)
            .round()
            .clamp(16.0, 64.0) as u32;

        let roundness = tolerant::<f32>(get("roundness"), DEFAULT_ROUNDNESS).clamp(0.0, 1.5);
        let window_radius = Radii::scaled(roundness).large.round() as u32;

        let visibility = tolerant(get("windowControls"), ChromeVisibility::default());
        let style = tolerant(get("windowControlsStyle"), ChromeStyle::default());
        let decoration_layout = gtk_decoration_layout(
            visibility,
            style,
            tolerant(get("windowControlsSide"), WindowControlsSide::default()),
        )
        .to_string();
        let buttons = visibility == ChromeVisibility::Always && style != ChromeStyle::None;
        let title = get("showWindowTitle").and_then(Value::as_bool) == Some(true);
        let gtk3_titlebars = buttons || title;

        let reduce_motion = get("reduceMotion").and_then(Value::as_bool) == Some(true);

        Self {
            icon_theme,
            cursor_theme,
            cursor_size,
            window_radius,
            decoration_layout,
            gtk3_titlebars,
            reduce_motion,
        }
    }
}

/// `iconTheme` in dark mode → its dark variant when [`DARK_ICON_VARIANTS`]
/// lists one; in light mode, without an answer, or for any other theme, as is.
fn icon_for_mode(icon_theme: String, dark: Option<bool>) -> String {
    if dark != Some(true) {
        return icon_theme;
    }
    DARK_ICON_VARIANTS
        .iter()
        .find(|(theme, _)| *theme == icon_theme)
        .map_or(icon_theme, |(_, variant)| (*variant).to_string())
}

/// `cursorTheme` exactly [`FOLLOWING_CURSOR_THEME`] → its white variant in
/// dark mode, its black one in light mode; anything else as is.
fn following_mode(cursor_theme: String, dark: Option<bool>) -> String {
    match dark {
        Some(dark) if cursor_theme == FOLLOWING_CURSOR_THEME => {
            format!(
                "{FOLLOWING_CURSOR_THEME}-{}",
                if dark { "White" } else { "Black" }
            )
        }
        _ => cursor_theme,
    }
}

/// `iconTheme`/`cursorTheme`: the parsed value if usable (same sanitizing
/// as a font family — see [`is_usable_family`]), else `default`.
fn resolve_theme_name(value: Option<&Value>, default: &str) -> String {
    let value = tolerant_string(value, default);
    if is_usable_family(&value) {
        value
    } else {
        default.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(appearance: Value) -> ResolvedDesktop {
        ResolvedDesktop::resolve(&appearance, None)
    }

    #[test]
    fn defaults_on_empty_appearance() {
        let desktop = resolve(serde_json::json!({}));
        assert_eq!(desktop.icon_theme, "Hatter");
        assert_eq!(desktop.cursor_theme, "Hyprnux");
        assert_eq!(desktop.cursor_size, 24);
        assert_eq!(desktop.window_radius, 16);
        assert_eq!(desktop.decoration_layout, ":maximize,close");
    }

    /// Hatter has no `Hatter-Dark`: the default stays Hatter in every mode.
    #[test]
    fn default_icon_theme_is_hatter_in_every_mode() {
        for dark in [Some(true), Some(false), None] {
            let desktop = ResolvedDesktop::resolve(&serde_json::json!({}), dark);
            assert_eq!(desktop.icon_theme, "Hatter", "dark {dark:?}");
        }
    }

    #[test]
    fn a_chosen_papirus_switches_to_its_dark_variant_only_when_dark_is_true() {
        let at = |dark| {
            ResolvedDesktop::resolve(&serde_json::json!({"iconTheme": "Papirus"}), dark).icon_theme
        };
        assert_eq!(at(Some(true)), "Papirus-Dark");
        assert_eq!(at(Some(false)), "Papirus");
        assert_eq!(at(None), "Papirus");
    }

    #[test]
    fn a_chosen_dark_variant_is_never_swapped_back() {
        let desktop = ResolvedDesktop::resolve(
            &serde_json::json!({"iconTheme": "Papirus-Dark"}),
            Some(false),
        );
        assert_eq!(desktop.icon_theme, "Papirus-Dark");
    }

    #[test]
    fn custom_icon_theme_is_never_dark_swapped() {
        let custom =
            ResolvedDesktop::resolve(&serde_json::json!({"iconTheme": "Tela"}), Some(true));
        assert_eq!(custom.icon_theme, "Tela");
    }

    #[test]
    fn unusable_icon_theme_falls_back_to_default() {
        let desktop = resolve(serde_json::json!({"iconTheme": " Tela"}));
        assert_eq!(desktop.icon_theme, "Hatter");
    }

    #[test]
    fn unusable_cursor_theme_falls_back_to_default() {
        let desktop = resolve(serde_json::json!({"cursorTheme": "Foo,Bar"}));
        assert_eq!(desktop.cursor_theme, "Hyprnux");
    }

    /// With no choice made, the default is Hyprnux, which follows the mode too.
    #[test]
    fn default_cursor_follows_the_mode() {
        let at = |dark| ResolvedDesktop::resolve(&serde_json::json!({}), dark).cursor_theme;
        assert_eq!(at(Some(true)), "Hyprnux-White");
        assert_eq!(at(Some(false)), "Hyprnux-Black");
        assert_eq!(at(None), "Hyprnux");
    }

    /// `Hyprnux` follows the mode, white in dark, black in light.
    #[test]
    fn hyprnux_cursor_follows_the_mode() {
        let hyprnux = serde_json::json!({"cursorTheme": "Hyprnux"});
        let at = |dark| ResolvedDesktop::resolve(&hyprnux, dark).cursor_theme;
        assert_eq!(at(Some(true)), "Hyprnux-White");
        assert_eq!(at(Some(false)), "Hyprnux-Black");
    }

    /// Without a dark/light answer, `Hyprnux` stays: its own folder is the black theme.
    #[test]
    fn hyprnux_cursor_without_a_mode_stays() {
        let desktop =
            ResolvedDesktop::resolve(&serde_json::json!({"cursorTheme": "Hyprnux"}), None);
        assert_eq!(desktop.cursor_theme, "Hyprnux");
    }

    /// A chosen variant, or a name that only resembles it, is never swapped.
    #[test]
    fn other_cursor_names_never_follow_the_mode() {
        for name in [
            "Hyprnux-White",
            "Hyprnux-Black",
            "hyprnux",
            "Bibata-Modern-Classic",
        ] {
            for dark in [Some(true), Some(false), None] {
                let desktop =
                    ResolvedDesktop::resolve(&serde_json::json!({"cursorTheme": name}), dark);
                assert_eq!(desktop.cursor_theme, name, "{name} at {dark:?}");
            }
        }
    }

    #[test]
    fn cursor_size_rounds_then_clamps() {
        assert_eq!(
            resolve(serde_json::json!({"cursorSize": 10})).cursor_size,
            16
        );
        assert_eq!(
            resolve(serde_json::json!({"cursorSize": 70.4})).cursor_size,
            64
        );
        assert_eq!(
            resolve(serde_json::json!({"cursorSize": 30.6})).cursor_size,
            31
        );
    }

    #[test]
    fn roundness_clamps_and_scales_the_window_radius() {
        assert_eq!(
            resolve(serde_json::json!({"roundness": 0.0})).window_radius,
            0
        );
        assert_eq!(
            resolve(serde_json::json!({"roundness": 1.5})).window_radius,
            24
        );
        assert_eq!(
            resolve(serde_json::json!({"roundness": 99.0})).window_radius,
            24
        );
        assert_eq!(
            resolve(serde_json::json!({"roundness": 0.73})).window_radius,
            12
        );
    }

    #[test]
    fn hidden_controls_or_the_none_style_leave_no_button() {
        let hidden = resolve(serde_json::json!({"windowControls": "hidden"}));
        assert_eq!(hidden.decoration_layout, ":");
        let none = resolve(serde_json::json!({"windowControlsStyle": "none"}));
        assert_eq!(none.decoration_layout, ":");
    }

    #[test]
    fn the_buttons_follow_the_side_and_malformed_keys_take_their_default() {
        assert_eq!(
            resolve(serde_json::json!({})).decoration_layout,
            ":maximize,close"
        );
        let left = resolve(serde_json::json!({"windowControlsSide": "left"}));
        assert_eq!(left.decoration_layout, "close,maximize:");
        let retired = resolve(serde_json::json!({"windowControlsSide": "centerLeft"}));
        assert_eq!(retired.decoration_layout, ":maximize,close");
        for value in [
            serde_json::json!("auto"),
            serde_json::json!("always"),
            serde_json::json!("never"),
            serde_json::json!(42),
            Value::Null,
        ] {
            let desktop = resolve(serde_json::json!({
                "windowControls": value,
                "windowControlsSide": "left",
            }));
            assert_eq!(desktop.decoration_layout, "close,maximize:");
        }
    }

    #[test]
    fn wrong_typed_keys_fall_back_without_affecting_siblings() {
        let desktop = resolve(serde_json::json!({
            "iconTheme": 42,
            "cursorTheme": true,
            "cursorSize": "big",
            "roundness": "flat",
        }));
        assert_eq!(desktop.icon_theme, "Hatter");
        assert_eq!(desktop.cursor_theme, "Hyprnux");
        assert_eq!(desktop.cursor_size, 24);
        assert_eq!(desktop.window_radius, 16);
    }
}
