//! Font resolution: family sanitizing/fallback and per-role point-size math.
//!
//! Mirrors `hyprnux-ui`'s `FontPrefs`/`FontSizes`/`Typography::derive`
//! (`hyprnux-ui/src/appearance.rs`,
//! `hyprnux-ui/src/tokens/typography.rs`) formula-for-formula, so
//! the two crates never drift on what a given `appearance.json` resolves
//! to — see `docs/desktop-sync-vectors.json`'s cross-check test in
//! `hyprnux-ui` for the guard. Unlike `hyprnux-ui`, this crate has no font
//! backend to ask "is this installed": it only sanitizes a family name
//! against a handful of characters that would break the text formats below,
//! and never knows whether the result actually resolves to a real font.
//!
//! Only the roles the generated files use are resolved (body, mono, window
//! title): the small and menu roles fed KDE's `kdeglobals` only.

use serde_json::Value;

pub(crate) const DEFAULT_BODY_FAMILY: &str = "DM Sans";
pub(crate) const DEFAULT_MONO_FAMILY: &str = "JetBrains Mono";

const DEFAULT_BODY_SIZE: f32 = 14.0;
const DEFAULT_MONO_SIZE: f32 = 13.0;
const DEFAULT_WINDOW_TITLE_SIZE: f32 = 16.0;
const DEFAULT_SCALE: f32 = 1.0;

/// One resolved role: a sanitized family name and its computed pixel size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RoleFont {
    pub family: String,
    pub px: u32,
}

impl RoleFont {
    /// `floor(px * 0.75 * 2 + 0.5) / 2` — `px` converted to points, rounded
    /// to the nearest half point (ties up). Always a multiple of `0.5`.
    fn pt(&self) -> f64 {
        (self.px as f64 * 0.75 * 2.0 + 0.5).floor() / 2.0
    }

    /// Pango font description text (GTK): `"{family}, {pt}"`. The comma
    /// keeps a family ending in a style word ("… Medium", "… Condensed")
    /// from being parsed as that style.
    pub fn pango(&self) -> String {
        format!("{}, {}", self.family, format_pt(self.pt()))
    }
}

/// Formats a point size that is always a multiple of `0.5`: a whole number
/// prints with no decimal (`"10"`), anything else with exactly one
/// (`"10.5"`).
fn format_pt(pt: f64) -> String {
    if pt.fract() == 0.0 {
        format!("{}", pt as i64)
    } else {
        format!("{pt:.1}")
    }
}

/// Every role this generator resolves a family and pixel size for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedFonts {
    pub body: RoleFont,
    pub mono: RoleFont,
    pub window_title: RoleFont,
}

impl ResolvedFonts {
    /// Reads and resolves every role from the effective `appearance.json`,
    /// tolerating a missing/malformed `appearance` and any missing/wrong-typed
    /// key inside it — see this crate's README for the
    /// exact per-key defaults and clamp ranges.
    pub fn resolve(appearance: &Value) -> Self {
        let obj = appearance.as_object();
        let get = |key: &str| obj.and_then(|map| map.get(key));

        let font_family = tolerant_string(get("fontFamily"), DEFAULT_BODY_FAMILY);
        let font_family_mono = tolerant_string(get("fontFamilyMono"), DEFAULT_MONO_FAMILY);
        let font_family_window_title = tolerant_string(get("fontFamilyWindowTitle"), "");

        let scale = tolerant::<f32>(get("textScale"), DEFAULT_SCALE).clamp(0.9, 2.0) as f64;

        // `fontSizes` not an object at all (missing, or a non-object JSON
        // value) means "every size falls back to its own default" — same
        // effect as an empty object, achieved here by simply handing `None`
        // to every per-field `tolerant` lookup below.
        let sizes = get("fontSizes").and_then(Value::as_object);
        let size_of =
            |key: &str, default: f32| tolerant::<f32>(sizes.and_then(|m| m.get(key)), default);

        let body_size = clamp_size(size_of("body", DEFAULT_BODY_SIZE), 10.0, 24.0);
        let mono_size = clamp_size(size_of("mono", DEFAULT_MONO_SIZE), 9.0, 24.0);
        let window_title_size = clamp_size(
            size_of("windowTitle", DEFAULT_WINDOW_TITLE_SIZE),
            10.0,
            32.0,
        );

        let body_family = resolve_primary(&font_family, DEFAULT_BODY_FAMILY);
        let mono_family = resolve_primary(&font_family_mono, DEFAULT_MONO_FAMILY);
        let window_title_family = resolve_role(&font_family_window_title, &body_family);

        Self {
            body: RoleFont {
                family: body_family,
                px: px(body_size, scale),
            },
            mono: RoleFont {
                family: mono_family,
                px: px(mono_size, scale),
            },
            window_title: RoleFont {
                family: window_title_family,
                px: px(window_title_size, scale),
            },
        }
    }
}

/// `round()` (half away from zero) then clamp — `FontSizes::clamped`'s
/// per-field formula, field for field.
fn clamp_size(size: f32, min: f32, max: f32) -> f32 {
    size.round().clamp(min, max)
}

/// `max(9, floor(size * scale + 0.5))`, computed in `f64` from the
/// already-clamped `f32` size — `Typography::derive`'s own `px()`.
fn px(size: f32, scale: f64) -> u32 {
    (size as f64 * scale + 0.5).floor().max(9.0) as u32
}

/// `fontFamily`/`fontFamilyMono`: the parsed value if usable, else
/// `default`.
fn resolve_primary(value: &str, default: &str) -> String {
    if is_usable_family(value) {
        value.to_string()
    } else {
        default.to_string()
    }
}

/// `fontFamilyWindowTitle`: the role key
/// if usable, else the already-resolved body family — this is also how an
/// empty string ("same as body") degrades: it's simply unusable.
fn resolve_role(value: &str, body_family: &str) -> String {
    if is_usable_family(value) {
        value.to_string()
    } else {
        body_family.to_string()
    }
}

/// A family name is usable as-is — no trimming — if it's non-empty, doesn't
/// start or end with whitespace, and contains none of: a control character
/// (`< U+0020` or `U+007F`), `\`, `"`, `,`, `;`, `=`, `@`. Apostrophes and
/// non-ASCII are fine (escaped downstream where needed — see
/// `render::MANAGED_HEADER`'s doc and `ops`'s GVariant escaping).
pub(crate) fn is_usable_family(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    if name.starts_with(char::is_whitespace) || name.ends_with(char::is_whitespace) {
        return false;
    }
    !name.chars().any(|c| {
        let code = c as u32;
        code < 0x20 || code == 0x7F || matches!(c, '\\' | '"' | ',' | ';' | '=' | '@')
    })
}

/// Parses `value` as `T`, falling back to `default` on anything missing or
/// malformed (wrong JSON type, `null`) — tolerant per field, mirroring
/// `hyprnux-ui`'s `appearance::cascade::tolerant_value` but silent: this
/// crate is a pure library and never prints to stderr. `pub(crate)`: also
/// reused by [`crate::desktop`] for its own tolerant keys (`iconTheme`,
/// `cursorSize`, `roundness`, …), so the "missing/malformed falls back to
/// this field's own default" rule stays in one place.
pub(crate) fn tolerant<T: serde::de::DeserializeOwned>(value: Option<&Value>, default: T) -> T {
    match value {
        None => default,
        Some(v) => serde_json::from_value(v.clone()).unwrap_or(default),
    }
}

/// [`tolerant`] specialized to an owned `String`, for readability at call
/// sites that pass a `&str` default.
pub(crate) fn tolerant_string(value: Option<&Value>, default: &str) -> String {
    tolerant(value, default.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_family_accepts_plain_names() {
        assert!(is_usable_family("DM Sans"));
        assert!(is_usable_family("Foo's Sans"));
        assert!(is_usable_family("Google Sans Flex Medium"));
    }

    #[test]
    fn usable_family_rejects_empty() {
        assert!(!is_usable_family(""));
    }

    #[test]
    fn usable_family_rejects_leading_or_trailing_whitespace() {
        assert!(!is_usable_family(" DM Sans"));
        assert!(!is_usable_family("DM Sans "));
    }

    #[test]
    fn usable_family_rejects_banned_characters() {
        for name in [
            "Foo, Bar",
            "Foo\\Bar",
            "Foo \"X\"",
            "Foo@wght=500",
            "Foo\nBar",
            "Foo;Bar",
        ] {
            assert!(!is_usable_family(name), "expected {name:?} to be unusable");
        }
    }

    #[test]
    fn resolve_defaults_on_empty_appearance() {
        let fonts = ResolvedFonts::resolve(&serde_json::json!({}));
        assert_eq!(fonts.body.family, "DM Sans");
        assert_eq!(fonts.mono.family, "JetBrains Mono");
        assert_eq!(fonts.window_title.family, "DM Sans");
        assert_eq!(fonts.body.px, 14);
        assert_eq!(fonts.mono.px, 13);
        assert_eq!(fonts.window_title.px, 16);
    }

    #[test]
    fn resolve_defaults_on_non_object_appearance() {
        let array = ResolvedFonts::resolve(&serde_json::json!([]));
        let string = ResolvedFonts::resolve(&serde_json::json!("x"));
        let defaults = ResolvedFonts::resolve(&serde_json::json!({}));
        assert_eq!(array, defaults);
        assert_eq!(string, defaults);
    }

    #[test]
    fn role_families_fall_back_to_resolved_body_family() {
        let fonts = ResolvedFonts::resolve(&serde_json::json!({
            "fontFamily": "Inter",
            "fontFamilySmall": "",
            "fontFamilyMenu": null,
            "fontFamilyWindowTitle": 42,
        }));
        assert_eq!(fonts.body.family, "Inter");
        assert_eq!(fonts.window_title.family, "Inter");
    }

    #[test]
    fn unsafe_family_falls_back_to_default() {
        let fonts = ResolvedFonts::resolve(&serde_json::json!({"fontFamily": " DM Sans"}));
        assert_eq!(fonts.body.family, "DM Sans");
    }

    #[test]
    fn pt_formats_whole_numbers_without_decimal() {
        let role = RoleFont {
            family: "X".into(),
            px: 13,
        };
        assert_eq!(role.pango(), "X, 10");
    }

    #[test]
    fn pt_formats_half_points_with_one_decimal() {
        let role = RoleFont {
            family: "X".into(),
            px: 14,
        };
        assert_eq!(role.pango(), "X, 10.5");
    }

    #[test]
    fn px_floors_at_nine() {
        // caption 9, scale 0.9 -> 8.1 -> floor(8.6) = 8 -> clamped up to 9.
        assert_eq!(px(9.0, 0.9), 9);
    }
}
