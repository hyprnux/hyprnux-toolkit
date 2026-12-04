//! Runtime-configurable appearance settings, shared by every `hyprnux-ui`
//! consumer.
//!
//! The `Appearance` model, its plain sub-types, the `appearance.json`
//! five-tier cascade ([`cascade`]) and the pure day/night computation
//! ([`daynight`]) live in the standalone `hyprnux-appearance` crate
//! (iced-free, for a future portal daemon or other non-`iced` tool).
//! [`palette`]'s data model/parsing, `tokens::accent`'s math and
//! `tokens::colors::SemanticColors` live there too — see those modules' own
//! docs. This module re-exports all of that under the paths consumers
//! use, and keeps only what genuinely needs `iced` or another
//! UI-toolkit-flavored dependency:
//!
//! - [`palette`] — the `iced::Task`-returning `load_previews` (shells out to
//!   `hyprnux-palette`) and its `PreviewSource`; everything else in this
//!   module just aliases/wraps `hyprnux_appearance::appearance::palette`.
//! - [`system_theme`] — the day/night `iced::Subscription`, built on
//!   `hyprnux_appearance::appearance::daynight`.
//! - [`watch`] — the inotify-driven `iced::Subscription` over the cascade,
//!   built on `hyprnux_appearance::appearance::cascade::load`.
//! - [`parse_hex_color`]/[`format_hex_color`] — `iced::Color` conversions,
//!   delegating to `hyprnux_appearance::color::Rgba`.
//!
//! [`Appearance`] is the single struct every app loads, watches, and hands
//! to [`crate::theme::HyprnuxTheme::apply_appearance`] — the concrete alias
//! `hyprnux_appearance::appearance::AppearanceModel<palette::Palette>` (see that
//! crate's own module doc for why `Appearance` is generic over its
//! `palette` slot at all). Changes to any tier are picked up live via
//! [`watch::subscription`], purely event-driven (inotify), never polled.
//!
//! `theme: ThemeMode::System` needs an actual dark/light answer at apply
//! time; [`system_theme`] resolves that from a real day/night rhythm (sun
//! position at the system's own location, or a fixed custom time window —
//! see `hyprnux_appearance::appearance::daynight` and
//! `docs/auto-theme-daynight-plan.md`), not the desktop portal.
//!
//! The worst-case WCAG contrast score (`contrast::score`) is **not** part
//! of `Appearance` — it's derived, not a preference, and lives in its own
//! small state file (see [`state_path`]/[`publish_contrast`]) rather than
//! in the watched preferences file.

pub mod palette;
#[cfg(target_os = "linux")]
pub mod system_theme;
#[cfg(not(target_os = "linux"))]
#[path = "appearance/system_theme_not_linux.rs"]
pub mod system_theme;
#[cfg(target_os = "linux")]
pub mod watch;
#[cfg(not(target_os = "linux"))]
#[path = "appearance/watch_not_linux.rs"]
pub mod watch;

// The `Appearance` model, its plain sub-types, and the pure day/night
// computation live in `hyprnux-appearance`. Re-exported here under this
// crate's own `appearance::…` paths, which every consumer uses.
pub use hyprnux_appearance::appearance::daynight;

/// The `appearance.json` five-tier cascade — every item re-exported as-is
/// from `hyprnux-appearance`'s own `appearance::cascade` except [`load`](cascade::load),
/// which this module wraps to additionally fill in the
/// [`Appearance::palette`] slot: the core crate's own `cascade::load` always
/// returns `palette: None` (it has no palette type of its own — see
/// `Appearance`'s own doc), so this is the one place that difference has to
/// be bridged for every consumer that calls `appearance::cascade::load()`
/// expecting a fully-resolved `Appearance`.
pub mod cascade {
    pub use hyprnux_appearance::appearance::cascade::*;

    /// Loads and deep-merges the five tiers (see the re-exported items'
    /// own docs for the full cascade), then fills in the derived Material
    /// You palette state straight from disk via
    /// [`super::palette::load_palette`].
    pub fn load() -> super::Appearance {
        hyprnux_appearance::appearance::cascade::load().with_palette(super::palette::load_palette())
    }
}
pub use daynight::ColorScheme;
pub use hyprnux_appearance::appearance::scheme::theme_forced_by_qa_env;
pub use hyprnux_appearance::appearance::{
    publish_contrast, published_ratio, resolve_override, state_path, BackgroundMode,
    ColorSchemeConfig, ColorSchemeSource, ColorSchemeVariant, ContrastVerdict, FontPrefs,
    FontSizes, LiquidPresetName, ScheduleLocation, ScheduleMode, ThemeMode, ThemeSchedule,
    TimeOfDay,
};
pub use palette::{
    load_previews, parse_all_variants_json, Palette, PalettePreviews, PaletteSource, PreviewSource,
    SchemeRoles,
};
pub use system_theme::system_color_scheme_subscription;
pub use watch::subscription;

/// `Appearance::window_controls`' type — re-exported under the name the
/// plan and this module's own docs use, rather than a duplicate enum.
/// See [`crate::components::window_chrome::ChromeVisibility`] for the
/// chrome-rendering side of this same setting.
pub use crate::components::window_chrome::ChromeVisibility as ControlsVisibility;

/// `Appearance::window_controls_style`/`window_controls_side`/
/// `navigation_style`/`shell_composition`'s types — persisted, user-selectable settings. See each type's own doc for its
/// shipped default and the alternatives it offers.
pub use crate::components::{ChromeStyle, NavStyle, ShellComposition, WindowControlsSide};
pub use hyprnux_appearance::appearance::{SecondaryButtonStyle, SuperKeyStyle};

/// `Appearance::text_legibility`'s type — re-exported from `tokens` rather
/// than duplicated here, same convention as the `components` re-exports
/// above. See [`TextLegibility`]'s own doc for what each variant changes.
pub use crate::tokens::colors::TextLegibility;

/// The full set of user-facing visual preferences this design system
/// exposes — `hyprnux-appearance`'s [`hyprnux_appearance::appearance::
/// Appearance`] model, concretized with this crate's own `iced::Color`-typed
/// [`Palette`] for its `palette` slot (see that crate's module doc on why
/// `Appearance` is generic over it). Every existing field/method/struct-
/// literal usage keeps working unchanged: this is the exact same struct,
/// just named via a type alias rather than defined inline here.
pub type Appearance = hyprnux_appearance::appearance::AppearanceModel<Palette>;

/// `iced::Color <-> hyprnux_appearance::color::Rgba` — the one conversion
/// every wrapper in this crate that bridges to `hyprnux-appearance`'s
/// iced-free color math needs. Trivial (the two types are
/// field-for-field identical), but kept as named functions rather than
/// inlined `Rgba { r: c.r, .. }` literals at each call site so the bridge
/// itself has one place to read.
pub(crate) fn to_rgba(c: iced::Color) -> hyprnux_appearance::color::Rgba {
    hyprnux_appearance::color::Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// The other direction of [`to_rgba`].
pub(crate) fn from_rgba(c: hyprnux_appearance::color::Rgba) -> iced::Color {
    iced::Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Parses `"#rrggbb"` into an [`iced::Color`]. Returns `None` (rather than
/// a gray placeholder) on anything malformed, so a caller can fall back to
/// a theme-appropriate default instead of a jarring mid-gray. The actual
/// parse lives in `hyprnux_appearance::color::Rgba::parse_hex`; this just
/// converts the result.
pub fn parse_hex_color(hex: &str) -> Option<iced::Color> {
    hyprnux_appearance::color::Rgba::parse_hex(hex).map(from_rgba)
}

/// Formats `color`'s RGB as `"#RRGGBB"` (alpha ignored), the inverse of
/// [`parse_hex_color`] and the format every color key in this file uses.
pub fn format_hex_color(color: iced::Color) -> String {
    to_rgba(color).format_hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hex() {
        let c = parse_hex_color("#4D8FEB").expect("valid hex");
        assert!((c.r - 0x4D as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn formats_hex_as_the_inverse_of_parse() {
        let c = parse_hex_color("#4D8FEB").expect("valid hex");
        assert_eq!(format_hex_color(c), "#4D8FEB");
    }

    #[test]
    fn rejects_malformed_hex() {
        assert!(parse_hex_color("not-a-color").is_none());
        assert!(parse_hex_color("#fff").is_none());
    }

    /// `hyprnux-desktop-sync` computes GTK/Qt font sizes on its
    /// own, without depending on `hyprnux-ui`. This runs its vectors through
    /// `hyprnux-appearance`'s own tolerant parse
    /// ([`hyprnux_appearance::appearance::cascade::deserialize_tolerant`],
    /// `pub` specifically so this test can reach it) and
    /// [`crate::tokens::Typography::derive`] so the two can't drift apart.
    /// It lives here, not in `hyprnux-appearance`'s own `cascade.rs` test
    /// module, because it spans both crates: `Typography` is in
    /// `hyprnux-ui`. Skipped: vectors whose family
    /// fell back for an unsafe character (`sanitized`, a desktop-sync-only
    /// rule) and non-object appearances. Families use the `""` →
    /// body-family rule, not the installed-font check of
    /// `HyprnuxTheme::set_fonts`.
    #[test]
    fn desktop_sync_vectors_match_typography_derive() {
        use crate::tokens::{TitleScaling, Typography};
        use hyprnux_appearance::appearance::cascade::deserialize_tolerant;
        use std::path::PathBuf;

        #[derive(serde::Deserialize)]
        struct VectorFile {
            vectors: Vec<Vector>,
        }
        #[derive(serde::Deserialize)]
        struct Vector {
            name: String,
            appearance: serde_json::Value,
            sanitized: bool,
            resolved: std::collections::HashMap<String, Role>,
        }
        #[derive(serde::Deserialize)]
        struct Role {
            family: String,
            px: u32,
        }

        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../hyprnux-desktop-sync/docs/desktop-sync-vectors.json");
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("reading {path:?}: {err}"));
        let file: VectorFile =
            serde_json::from_str(&text).expect("desktop-sync-vectors.json is valid JSON");

        let mut checked = 0;
        for vector in file.vectors {
            if vector.sanitized || !vector.appearance.is_object() {
                continue;
            }
            checked += 1;

            let fonts = deserialize_tolerant(vector.appearance).clamped().fonts;
            let derived = Typography::derive(&fonts, TitleScaling::Additive);
            let or_body = |role: &str| {
                if role.is_empty() {
                    fonts.family.clone()
                } else {
                    role.to_string()
                }
            };
            let actual = [
                ("body", fonts.family.clone(), derived.body),
                ("mono", fonts.mono.clone(), derived.mono),
                ("small", or_body(&fonts.small), derived.caption),
                ("menu", or_body(&fonts.menu), derived.menu),
                (
                    "windowTitle",
                    or_body(&fonts.window_title),
                    derived.window_title,
                ),
            ];
            for (role, family, px) in actual {
                let expected = &vector.resolved[role];
                assert_eq!(
                    (family.as_str(), px as u32),
                    (expected.family.as_str(), expected.px),
                    "vector {:?}, role {role}",
                    vector.name
                );
            }
        }
        assert!(checked > 0, "no desktop-sync vector was checked");
    }
}
