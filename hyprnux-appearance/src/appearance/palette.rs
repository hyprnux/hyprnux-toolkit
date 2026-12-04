//! `$XDG_STATE_HOME/hyprnux/palette.json` — the resolved
//! Material You palette the separate `hyprnux-palette` binary writes on
//! every wallpaper/`colorScheme` change, and this module reads. **Derived
//! state, not a preference**: nobody edits this file by hand, and it lives
//! outside the `appearance.json` cascade entirely — same "computed, not
//! user-set" reasoning as `appearance-state.json`'s contrast score
//! (see [`super::state_path`]'s doc), just a different producer and a
//! richer shape.
//!
//! This module is iced-free (its color fields are generic, see
//! [`Palette`]'s own doc): a non-`iced` tool (`hyprnux-desktop-sync`, later
//! a portal daemon) needs to read the exact same `palette.json` and resolve
//! the exact same `accent`/`accentContainer` values `hyprnux-ui`'s
//! `theme::HyprnuxTheme` does (see
//! [`crate::color::semantic::SemanticColors::resolve_for`]).
//! `hyprnux-ui` never computes a palette itself (no `material-colors`/
//! image-decode dependency in either crate) — it only reads one another
//! binary already wrote; **what lives in `hyprnux-ui`**: [`PreviewSource`],
//! `load_previews`, and the subprocess runner behind it — all reached only
//! through an `iced::Task`, so they are iced-flavored plumbing in
//! `hyprnux-ui`'s own `appearance::palette` module, which wraps every item
//! below.
//!
//! Frozen format:
//!
//! ```json
//! {
//!   "version": 1,
//!   "source": "wallpaper",
//!   "image": "/path/to/wallpaper.png",
//!   "variant": "tonalSpot",
//!   "seed": "#4d8feb",
//!   "light": {
//!     "primary": "#...", "onPrimary": "#...",
//!     "primaryContainer": "#...", "onPrimaryContainer": "#...",
//!     "...": "..."
//!   },
//!   "dark": { "...": "..." }
//! }
//! ```
//!
//! [`load_palette`] never panics and never errors outward: a missing,
//! unreadable, malformed, wrong-`version`, or `primary`-less file is simply
//! `None` — `hyprnux-ui`'s own `appearance::cascade::load` wrapper treats
//! that exactly like "no palette loaded yet", falling all the way back to
//! the `accentColor`-based path. Every other field degrades
//! individually instead (a bad/missing `onPrimary`, an unknown `variant`
//! name, a non-hex `seed`, …) rather than invalidating the whole file — the
//! same "degrade the field, never the whole struct" convention
//! [`super::cascade::deserialize_tolerant`] uses for `appearance.json`
//! itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::appearance::ColorSchemeVariant;
use crate::color::Rgba;

/// One mode's (light or dark) M3 role set. `primary`/`on_primary`/
/// `primary_container`/`on_primary_container` are the consumed roles
/// (typed fields); every other role `hyprnux-palette` writes (`secondary`,
/// `surface`, `outline`, …) is kept in [`Self::other`], keyed by its
/// camelCase name exactly as the file spells it, so consumption can widen
/// without another file-format change.
///
/// Generic over its color type (`SchemeRoles<C = Rgba>`) —
/// `hyprnux-ui` aliases its own `appearance::SchemeRoles` to
/// `SchemeRoles<iced::Color>` and uses [`Self::map_colors`] to get there
/// from this crate's own parse result.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemeRoles<C = Rgba> {
    pub primary: C,
    pub on_primary: C,
    pub primary_container: C,
    pub on_primary_container: C,
    /// Every other role this scheme carries, keyed by its camelCase name
    /// (`"secondary"`, `"surface"`, `"outline"`, …) — parsed the same way
    /// as the four named roles above, silently skipped if its value isn't
    /// a valid `"#rrggbb"` string.
    pub other: HashMap<String, C>,
}

impl<C: Copy> SchemeRoles<C> {
    /// Converts every color field through `f` — see [`Palette::map_colors`]'s
    /// doc for why this exists.
    pub fn map_colors<D>(&self, f: impl Fn(C) -> D) -> SchemeRoles<D> {
        SchemeRoles {
            primary: f(self.primary),
            on_primary: f(self.on_primary),
            primary_container: f(self.primary_container),
            on_primary_container: f(self.on_primary_container),
            other: self.other.iter().map(|(k, v)| (k.clone(), f(*v))).collect(),
        }
    }
}

/// A fully-loaded palette — see this module's doc for the on-disk shape.
/// Never constructed with a missing `primary` in either scheme; see
/// [`load_palette`]. Generic over its color type — see [`SchemeRoles`]'s
/// own doc.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette<C = Rgba> {
    pub light: SchemeRoles<C>,
    pub dark: SchemeRoles<C>,
    /// The seed color `hyprnux-palette` derived the whole scheme from —
    /// the wallpaper's dominant color, or a user-picked hex, depending on
    /// [`Self::source`]. Falls back to `light.primary` when absent or
    /// unparsable (never invalidates the whole file).
    pub seed: C,
    /// Falls back to [`ColorSchemeVariant::default`] (`TonalSpot`) when
    /// absent or unrecognized.
    pub variant: ColorSchemeVariant,
    /// Falls back to [`PaletteSource::Wallpaper`] when absent or
    /// unrecognized.
    pub source: PaletteSource,
    /// The wallpaper path this palette was derived from, `None` for a
    /// bare-seed palette (`source == Seed`) or when the key is absent.
    pub image: Option<String>,
}

impl<C: Copy> Palette<C> {
    /// Converts every color field (recursively, through [`SchemeRoles::
    /// map_colors`]) through `f` — the bridge from this crate's own `Rgba`
    /// (what [`load_palette`]/[`load_palette_from`] always parse into) to a
    /// consumer's own color type. `hyprnux-ui` calls this with its own
    /// `Rgba -> iced::Color` conversion; this crate never needs to know
    /// `iced::Color` exists.
    pub fn map_colors<D>(&self, f: impl Fn(C) -> D) -> Palette<D> {
        Palette {
            light: self.light.map_colors(&f),
            dark: self.dark.map_colors(&f),
            seed: f(self.seed),
            variant: self.variant,
            source: self.source,
            image: self.image.clone(),
        }
    }
}

/// [`Palette::source`] — which input `hyprnux-palette` actually used, for
/// the showcase's caption text. Unrelated to
/// [`crate::appearance::ColorSchemeConfig::source`] (accent vs. wallpaper):
/// that one picks *whether* a palette applies to the theme at all; this one
/// records what the palette file itself was seeded from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteSource {
    Wallpaper,
    Seed,
}

/// `$XDG_STATE_HOME/hyprnux/palette.json`, falling back to
/// `$HOME/.local/state/hyprnux/palette.json` — same resolution as
/// [`super::state_path`] ([`super::state_home`]), different filename;
/// `None` with no home folder known.
pub fn palette_path() -> Option<PathBuf> {
    Some(super::state_home()?.join("hyprnux").join("palette.json"))
}

/// `HYPRNUX_PALETTE_FILE` — **QA only**. Points [`load_palette`] at
/// a fixture file instead of the real state path, the same convention
/// `hyprnux-ui`'s `appearance::system_theme`'s `HYPRNUX_DAYNIGHT_NOW` uses —
/// set by the showcase's `--palette-file <PATH>` flag before iced starts.
/// Never set by a shipped app.
#[cfg(unix)]
const PALETTE_FILE_OVERRIDE_ENV: &str = "HYPRNUX_PALETTE_FILE";

/// The file [`load_palette`] reads: [`palette_path`], or
/// [`PALETTE_FILE_OVERRIDE_ENV`] when set (QA). What a watcher must watch
/// (`appearance::scheme::inputs` lists this, not `palette_path`, so a QA
/// fixture's changes are seen too). `None` with neither: no home folder
/// known, so no palette.
#[cfg(unix)]
pub fn palette_source_path() -> Option<PathBuf> {
    std::env::var_os(PALETTE_FILE_OVERRIDE_ENV)
        .map(PathBuf::from)
        .or_else(palette_path)
}

/// Where there is no XDG there is no palette file, and the QA variable is not read either.
#[cfg(not(unix))]
pub fn palette_source_path() -> Option<PathBuf> {
    None
}

/// Loads and parses [`palette_source_path`] — see this module's doc for
/// exactly which malformed shapes degrade to `None` versus per-field.
/// Always parses colors into this crate's own [`Rgba`]; `hyprnux-ui`'s own
/// `appearance::palette::load_palette` wraps this and converts to
/// `iced::Color` via [`Palette::map_colors`].
///
/// Lenient: a missing file and a broken one both give `None` (the accent
/// then falls back to `accentColor`). A long-running consumer that must
/// keep its last good palette through a broken write uses
/// [`read_palette`], which tells the two apart.
pub fn load_palette() -> Option<Palette<Rgba>> {
    read_palette().ok().flatten()
}

/// Why [`read_palette`] couldn't use a `palette.json` that is there.
#[derive(Debug)]
pub enum PaletteError {
    /// The file exists but can't be read.
    Unreadable(std::io::Error),
    /// It isn't JSON.
    NotJson(serde_json::Error),
    /// It's JSON, but not a version 1 palette with both schemes.
    BadShape,
}

impl std::fmt::Display for PaletteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PaletteError::Unreadable(e) => write!(f, "unreadable: {e}"),
            PaletteError::NotJson(e) => write!(f, "invalid JSON: {e}"),
            PaletteError::BadShape => write!(f, "not a version 1 palette with light and dark"),
        }
    }
}

impl std::error::Error for PaletteError {}

/// [`load_palette`], strict: `Ok(None)` when there is no palette
/// file (no wallpaper palette: a real state), `Err` when there is one that
/// can't be used, so the caller keeps the palette it had rather than
/// flipping the accent to `accentColor` over a half-written or broken file.
/// With no home folder known there is no palette file: `Ok(None)`.
pub fn read_palette() -> Result<Option<Palette<Rgba>>, PaletteError> {
    match palette_source_path() {
        Some(path) => read_palette_from(&path),
        None => Ok(None),
    }
}

/// [`read_palette`] for a given path.
#[cfg(unix)]
pub fn read_palette_from(path: &Path) -> Result<Option<Palette<Rgba>>, PaletteError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(PaletteError::Unreadable(e)),
    };
    let value: Value = serde_json::from_str(&text).map_err(PaletteError::NotJson)?;
    parse_palette_value(&value)
        .map(Some)
        .ok_or(PaletteError::BadShape)
}

/// [`read_palette`] for a given path, where nothing of the system is read: no palette.
#[cfg(not(unix))]
pub fn read_palette_from(_path: &Path) -> Result<Option<Palette<Rgba>>, PaletteError> {
    Ok(None)
}

/// The pure, path-in half of [`load_palette`] — exposed directly so a test
/// (or the showcase's fixtures, `hyprnux-ui`'s
/// `examples/showcase/fixtures/palette-*.json`) can load a known file
/// without going through the env-var indirection. Reads and parses the JSON
/// text, then delegates to [`parse_palette_value`] for the actual shape
/// validation.
pub fn load_palette_from(path: &Path) -> Option<Palette<Rgba>> {
    read_palette_from(path).ok().flatten()
}

/// The pure parse half of [`load_palette_from`]: turns an already-parsed
/// JSON `Value` (this module's own on-disk shape — see this module's doc)
/// into a [`Palette`], with no file I/O of its own. Exposed so a caller that
/// already has the value in hand — `hyprnux-desktop-sync`'s binary, handed a
/// `"palette"` key on stdin instead of a path to read — can parse it
/// directly, with the exact same tolerant-per-field rules
/// [`load_palette_from`] uses (see this module's doc for which malformed
/// shapes degrade to `None` versus per-field).
pub fn parse_palette_value(value: &Value) -> Option<Palette<Rgba>> {
    let obj = value.as_object()?;

    if obj.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }

    let light = parse_scheme(obj.get("light")?)?;
    let dark = parse_scheme(obj.get("dark")?)?;

    let seed = obj
        .get("seed")
        .and_then(Value::as_str)
        .and_then(Rgba::parse_hex)
        .unwrap_or(light.primary);
    let variant = obj
        .get("variant")
        .and_then(Value::as_str)
        .map(parse_variant)
        .unwrap_or_default();
    let source = match obj.get("source").and_then(Value::as_str) {
        Some("seed") => PaletteSource::Seed,
        _ => PaletteSource::Wallpaper,
    };
    let image = obj.get("image").and_then(Value::as_str).map(str::to_string);

    Some(Palette {
        light,
        dark,
        seed,
        variant,
        source,
        image,
    })
}

/// `"tonalSpot"`/`"vibrant"`/… -> [`ColorSchemeVariant`], degrading an
/// unrecognized name to the default (`TonalSpot`) rather than invalidating
/// the palette — same tolerant-field convention as everywhere else in this
/// crate's config parsing.
fn parse_variant(name: &str) -> ColorSchemeVariant {
    match name {
        "vibrant" => ColorSchemeVariant::Vibrant,
        "expressive" => ColorSchemeVariant::Expressive,
        "fidelity" => ColorSchemeVariant::Fidelity,
        "content" => ColorSchemeVariant::Content,
        "fruitSalad" => ColorSchemeVariant::FruitSalad,
        "rainbow" => ColorSchemeVariant::Rainbow,
        "neutral" => ColorSchemeVariant::Neutral,
        "monochrome" => ColorSchemeVariant::Monochrome,
        _ => ColorSchemeVariant::TonalSpot,
    }
}

/// Parses one `{"primary": "#..", "onPrimary": "#..", ...}` object. `None`
/// only when `value` isn't an object or `primary` is missing/unparsable —
/// see [`load_palette_from`]'s doc for why only this one role gates the
/// whole file's validity. A missing/unparsable `onPrimary`/
/// `primaryContainer`/`onPrimaryContainer` degrades to a plain, readable
/// placeholder instead (real `hyprnux-palette` output always carries all
/// four; this only matters for a hand-edited or partial fixture).
fn parse_scheme(value: &Value) -> Option<SchemeRoles<Rgba>> {
    let map = value.as_object()?;
    let primary = role(map, "primary")?;
    let on_primary = role(map, "onPrimary").unwrap_or(Rgba::from_rgb(1.0, 1.0, 1.0));
    let primary_container = role(map, "primaryContainer").unwrap_or(Rgba { a: 0.30, ..primary });
    let on_primary_container =
        role(map, "onPrimaryContainer").unwrap_or(Rgba::from_rgb(0.0, 0.0, 0.0));

    let known = [
        "primary",
        "onPrimary",
        "primaryContainer",
        "onPrimaryContainer",
    ];
    let mut other = HashMap::new();
    for (key, raw) in map {
        if known.contains(&key.as_str()) {
            continue;
        }
        if let Some(color) = raw.as_str().and_then(Rgba::parse_hex) {
            other.insert(key.clone(), color);
        }
    }

    Some(SchemeRoles {
        primary,
        on_primary,
        primary_container,
        on_primary_container,
        other,
    })
}

fn role(map: &Map<String, Value>, key: &str) -> Option<Rgba> {
    map.get(key)
        .and_then(Value::as_str)
        .and_then(Rgba::parse_hex)
}

// ============================================================================
// Variant previews — `hyprnux-palette --all-variants --print`'s
// output, loaded so a settings page can show all nine Material You variants
// side by side and let the user pick `colorScheme.variant` by eye instead of
// from a bare dropdown of names. Separate from [`Palette`]/[`load_palette`]
// above: those read the *resolved* `palette.json` state file this crate's
// theme actually applies; this is a fresh, on-demand computation of every
// variant from a given source, purely for the picker UI — never written to
// disk, never applied to the theme itself. The subprocess runner and its
// `iced::Task` wrapper live in `hyprnux-ui` (see this module's own doc); only
// the pure result type and its parser live here.
// ============================================================================

/// All nine Material You variants, computed from one seed color — the
/// parsed result of `hyprnux-palette --all-variants --print`, read by
/// `hyprnux-ui`'s own `appearance::palette::load_previews`. `variants` is in
/// the enum's declared order (`TonalSpot` first, `Monochrome` last), same
/// order `hyprnux-palette` itself emits and [`parse_all_variants_json`]
/// preserves.
#[derive(Debug, Clone, PartialEq)]
pub struct PalettePreviews<C = Rgba> {
    /// The seed color every variant was derived from — for a caption line,
    /// mirroring [`Palette::seed`].
    pub seed: C,
    /// `(variant, light, dark)` triples — one per variant this run's JSON
    /// carried usable roles for. Never empty (see [`parse_all_variants_json`]'s
    /// doc: an empty result degrades the whole thing to `None` instead).
    pub variants: Vec<(ColorSchemeVariant, SchemeRoles<C>, SchemeRoles<C>)>,
}

impl<C: Copy> PalettePreviews<C> {
    /// Converts every color field through `f` — see [`Palette::map_colors`]'s
    /// doc.
    pub fn map_colors<D>(&self, f: impl Fn(C) -> D) -> PalettePreviews<D> {
        PalettePreviews {
            seed: f(self.seed),
            variants: self
                .variants
                .iter()
                .map(|(v, light, dark)| (*v, light.map_colors(&f), dark.map_colors(&f)))
                .collect(),
        }
    }
}

/// Parses `hyprnux-palette --all-variants --print`'s stdout — see that
/// crate's README for the shape (`{"version":1,"source","image","seed",
/// "variants":{"tonalSpot":{"light":{...},"dark":{...}},...}}`). Tolerant,
/// same degrade-the-field convention as [`load_palette_from`]: an unknown
/// variant name in `variants` is simply not one we look for (we iterate our
/// own known list, [`ColorSchemeVariant::ALL`]) and a known variant whose
/// `light`/`dark` doesn't parse (missing `primary`, wrong shape, ...) is
/// skipped individually rather than invalidating every other variant.
/// `None` only when the envelope itself is unusable (bad JSON, wrong
/// `version`, no `variants` object) or when nothing usable is left once
/// every variant has been attempted.
pub fn parse_all_variants_json(text: &str) -> Option<PalettePreviews<Rgba>> {
    let value: Value = serde_json::from_str(text).ok()?;
    let obj = value.as_object()?;

    if obj.get("version").and_then(Value::as_i64) != Some(1) {
        return None;
    }

    let variants_obj = obj.get("variants")?.as_object()?;

    let mut variants = Vec::with_capacity(ColorSchemeVariant::ALL.len());
    for variant in ColorSchemeVariant::ALL {
        let Some(entry) = variants_obj.get(variant.name()).and_then(Value::as_object) else {
            continue;
        };
        let (Some(light), Some(dark)) = (
            entry.get("light").and_then(parse_scheme),
            entry.get("dark").and_then(parse_scheme),
        ) else {
            continue;
        };
        variants.push((variant, light, dark));
    }

    if variants.is_empty() {
        return None;
    }

    let seed = obj
        .get("seed")
        .and_then(Value::as_str)
        .and_then(Rgba::parse_hex)
        .unwrap_or(variants[0].1.primary);

    Some(PalettePreviews { seed, variants })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::testing::ScratchDir;

    /// `contents` in a `palette.json` of a test's own folder, kept while
    /// the returned [`ScratchDir`] lives.
    fn temp_file(label: &str, contents: &str) -> (ScratchDir, PathBuf) {
        let dir = ScratchDir::new(&format!("palette-{label}"));
        let path = dir.path().join("palette.json");
        std::fs::write(&path, contents).unwrap();
        (dir, path)
    }

    const VALID: &str = r##"{
        "version": 1,
        "source": "wallpaper",
        "image": "/home/user/Pictures/wall.png",
        "variant": "vibrant",
        "seed": "#4D8FEB",
        "light": {
            "primary": "#8B5000",
            "onPrimary": "#FFFFFF",
            "primaryContainer": "#FFDCBB",
            "onPrimaryContainer": "#2C1600",
            "surface": "#FFF8F4"
        },
        "dark": {
            "primary": "#FFB870",
            "onPrimary": "#4A2800",
            "primaryContainer": "#693C00",
            "onPrimaryContainer": "#FFDCBB",
            "surface": "#1A1310"
        }
    }"##;

    #[test]
    fn loads_a_well_formed_fixture() {
        let (_path_dir, path) = temp_file("valid", VALID);
        let palette = load_palette_from(&path).expect("valid fixture parses");
        assert_eq!(palette.light.primary, Rgba::parse_hex("#8B5000").unwrap());
        assert_eq!(palette.dark.primary, Rgba::parse_hex("#FFB870").unwrap());
        assert_eq!(
            palette.light.primary_container,
            Rgba::parse_hex("#FFDCBB").unwrap()
        );
        assert_eq!(palette.variant, ColorSchemeVariant::Vibrant);
        assert_eq!(palette.source, PaletteSource::Wallpaper);
        assert_eq!(
            palette.image.as_deref(),
            Some("/home/user/Pictures/wall.png")
        );
        assert_eq!(
            palette.light.other.get("surface").copied(),
            Some(Rgba::parse_hex("#FFF8F4").unwrap())
        );
    }

    /// [`parse_palette_value`] parses the same fixture text (pre-parsed into
    /// a `Value`, no file/path involved) exactly like [`load_palette_from`]
    /// does — the pure half `hyprnux-desktop-sync`'s binary calls directly
    /// for a `"palette"` key already read off stdin.
    #[test]
    fn parse_palette_value_matches_load_palette_from() {
        let value: Value = serde_json::from_str(VALID).unwrap();
        let from_value = parse_palette_value(&value).expect("valid value parses");
        let (_path_dir, path) = temp_file("parse-value-cross-check", VALID);
        let from_file = load_palette_from(&path).expect("valid fixture parses");
        assert_eq!(from_value, from_file);
    }

    #[test]
    fn read_palette_tells_a_missing_file_from_a_broken_one() {
        let missing = Path::new("/nonexistent-hyprnux-palette-test.json");
        assert!(matches!(read_palette_from(missing), Ok(None)));

        let (_not_json_dir, not_json) = temp_file("strict-not-json", "{ not valid json");
        assert!(matches!(
            read_palette_from(&not_json),
            Err(PaletteError::NotJson(_))
        ));
        let (_bad_shape_dir, bad_shape) =
            temp_file("strict-bad-shape", r#"{"version": 1, "light": {}}"#);
        assert!(matches!(
            read_palette_from(&bad_shape),
            Err(PaletteError::BadShape)
        ));
        let (_valid_dir, valid) = temp_file("strict-valid", VALID);
        assert!(matches!(read_palette_from(&valid), Ok(Some(_))));
    }

    #[test]
    fn missing_file_is_none() {
        assert_eq!(
            load_palette_from(Path::new("/nonexistent-hyprnux-palette-test.json")),
            None
        );
    }

    #[test]
    fn malformed_json_is_none() {
        let (_path_dir, path) = temp_file("malformed", "{ not valid json");
        assert_eq!(load_palette_from(&path), None);
    }

    #[test]
    fn wrong_version_is_none() {
        let (_path_dir, path) = temp_file(
            "wrong-version",
            r##"{"version": 2, "light": {"primary": "#000000"}, "dark": {"primary": "#000000"}}"##,
        );
        assert_eq!(load_palette_from(&path), None);
    }

    #[test]
    fn missing_primary_in_either_scheme_is_none() {
        let (_path_dir, path) = temp_file(
            "missing-primary-light",
            r##"{"version": 1, "light": {"onPrimary": "#FFFFFF"}, "dark": {"primary": "#000000"}}"##,
        );
        assert_eq!(load_palette_from(&path), None);

        let (_path_dir, path) = temp_file(
            "missing-primary-dark",
            r##"{"version": 1, "light": {"primary": "#000000"}, "dark": {"onPrimary": "#FFFFFF"}}"##,
        );
        assert_eq!(load_palette_from(&path), None);
    }

    #[test]
    fn missing_secondary_roles_degrade_to_placeholders_not_invalidation() {
        let (_path_dir, path) = temp_file(
            "minimal",
            r##"{"version": 1, "light": {"primary": "#8B5000"}, "dark": {"primary": "#FFB870"}}"##,
        );
        let palette = load_palette_from(&path).expect("primary alone is enough");
        assert_eq!(palette.light.primary, Rgba::parse_hex("#8B5000").unwrap());
        assert_eq!(palette.light.on_primary, Rgba::from_rgb(1.0, 1.0, 1.0));
        assert_eq!(palette.variant, ColorSchemeVariant::TonalSpot);
        assert_eq!(palette.source, PaletteSource::Wallpaper);
        assert_eq!(palette.image, None);
    }

    #[test]
    fn unknown_variant_degrades_to_tonal_spot() {
        let (_path_dir, path) = temp_file(
            "unknown-variant",
            r##"{"version": 1, "variant": "not-a-real-variant", "light": {"primary": "#8B5000"}, "dark": {"primary": "#FFB870"}}"##,
        );
        let palette = load_palette_from(&path).expect("valid otherwise");
        assert_eq!(palette.variant, ColorSchemeVariant::TonalSpot);
    }

    #[test]
    fn env_override_points_load_palette_at_a_fixture() {
        let _env = crate::testing::env_lock();

        let (_path_dir, path) = temp_file("env-override", VALID);
        unsafe { std::env::set_var(PALETTE_FILE_OVERRIDE_ENV, &path) };
        let palette = load_palette().expect("env override is read");
        assert_eq!(palette.light.primary, Rgba::parse_hex("#8B5000").unwrap());
        unsafe { std::env::remove_var(PALETTE_FILE_OVERRIDE_ENV) };
    }

    /// With no home folder known there is no palette file: no path, and
    /// reading gives no palette rather than an error. The QA override
    /// still points at its fixture.
    #[test]
    fn with_no_home_there_is_no_palette() {
        let _env = crate::testing::env_lock();
        crate::xdg::without_home(|| {
            assert_eq!(palette_path(), None);
            assert_eq!(palette_source_path(), None);
            assert!(matches!(read_palette(), Ok(None)));

            let (_path_dir, path) = temp_file("no-home-override", VALID);
            unsafe { std::env::set_var(PALETTE_FILE_OVERRIDE_ENV, &path) };
            assert_eq!(palette_source_path(), Some(path.clone()));
            assert!(load_palette().is_some());
            unsafe { std::env::remove_var(PALETTE_FILE_OVERRIDE_ENV) };
        });
    }

    // --- variant previews -----------------------------------------------------

    /// A minimal but complete `--all-variants --print` fixture: every one of
    /// the nine variants present, each carrying only `primary` (this
    /// module's own tolerant-per-field convention — see [`parse_scheme`]).
    fn all_variants_json(seed: &str) -> String {
        let mut variants = serde_json::Map::new();
        for variant in ColorSchemeVariant::ALL {
            variants.insert(
                variant.name().to_string(),
                serde_json::json!({
                    "light": {"primary": format!("#{:06x}", variants.len() * 0x001100)},
                    "dark": {"primary": "#000000"},
                }),
            );
        }
        serde_json::json!({
            "version": 1,
            "source": "seed",
            "image": null,
            "seed": seed,
            "variants": variants,
        })
        .to_string()
    }

    #[test]
    fn parse_all_variants_json_reads_every_variant_in_declared_order() {
        let json = all_variants_json("#4d8feb");
        let previews = parse_all_variants_json(&json).expect("well-formed fixture parses");

        assert_eq!(previews.seed, Rgba::parse_hex("#4d8feb").unwrap());
        assert_eq!(previews.variants.len(), 9);
        let order: Vec<ColorSchemeVariant> = previews.variants.iter().map(|(v, ..)| *v).collect();
        assert_eq!(
            order,
            vec![
                ColorSchemeVariant::TonalSpot,
                ColorSchemeVariant::Vibrant,
                ColorSchemeVariant::Expressive,
                ColorSchemeVariant::Fidelity,
                ColorSchemeVariant::Content,
                ColorSchemeVariant::FruitSalad,
                ColorSchemeVariant::Rainbow,
                ColorSchemeVariant::Neutral,
                ColorSchemeVariant::Monochrome,
            ]
        );
    }

    #[test]
    fn parse_all_variants_json_skips_one_malformed_variant_not_the_whole_file() {
        let mut value: Value = serde_json::from_str(&all_variants_json("#4d8feb")).unwrap();
        // Corrupt just "vibrant"'s light scheme (drop `primary` entirely).
        value["variants"]["vibrant"]["light"] = serde_json::json!({});

        let previews = parse_all_variants_json(&value.to_string())
            .expect("eight good variants are still usable");
        assert_eq!(previews.variants.len(), 8);
        assert!(previews
            .variants
            .iter()
            .all(|(v, ..)| *v != ColorSchemeVariant::Vibrant));
    }

    #[test]
    fn parse_all_variants_json_unknown_variant_key_is_ignored() {
        let mut value: Value = serde_json::from_str(&all_variants_json("#4d8feb")).unwrap();
        value["variants"]["notARealVariant"] =
            serde_json::json!({"light": {"primary": "#123456"}, "dark": {"primary": "#000000"}});

        let previews = parse_all_variants_json(&value.to_string()).unwrap();
        assert_eq!(previews.variants.len(), 9);
    }

    #[test]
    fn parse_all_variants_json_none_when_every_variant_is_unusable() {
        let value = serde_json::json!({
            "version": 1,
            "source": "seed",
            "image": null,
            "seed": "#4d8feb",
            "variants": {},
        });
        assert_eq!(parse_all_variants_json(&value.to_string()), None);
    }

    #[test]
    fn parse_all_variants_json_wrong_version_is_none() {
        let value = serde_json::json!({"version": 2, "variants": {}});
        assert_eq!(parse_all_variants_json(&value.to_string()), None);
    }

    #[test]
    fn parse_all_variants_json_malformed_is_none() {
        assert_eq!(parse_all_variants_json("{ not valid json"), None);
    }

    #[test]
    fn parse_all_variants_json_seed_falls_back_to_first_variants_primary() {
        let mut value: Value = serde_json::from_str(&all_variants_json("#4d8feb")).unwrap();
        value.as_object_mut().unwrap().remove("seed");

        let previews = parse_all_variants_json(&value.to_string()).unwrap();
        assert_eq!(previews.seed, previews.variants[0].1.primary);
    }
}
