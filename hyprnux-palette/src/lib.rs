//! Core, pure logic behind the `hyprnux-palette` CLI.
//!
//! Everything that can be tested without touching a real terminal, a real
//! `$HOME`, or a spawned process lives here: seed-color extraction from a
//! decoded image, Material You palette generation via the vendored
//! `material-colors` crate, JSON serialization with a stable key order, an
//! atomic file writer, and argument parsing. `src/main.rs` is a thin wrapper
//! that wires these to `std::env`/the filesystem and maps errors to exit
//! codes.
//!
//! See `README.md` for the CLI surface and the on-disk file format.

use std::ffi::OsString;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use hyprnux_appearance::xdg;
use material_colors::color::Argb;
use material_colors::dynamic_color::Variant;
use material_colors::quantize::{Quantizer, QuantizerCelebi};
use material_colors::scheme::Scheme;
use material_colors::score::Score;
use material_colors::theme::ThemeBuilder;
use serde::Serialize;

/// The nine Material You variants, spelled exactly as the CLI/JSON accept
/// and emit them.
pub const VARIANT_NAMES: [&str; 9] = [
    "tonalSpot",
    "vibrant",
    "expressive",
    "fidelity",
    "content",
    "fruitSalad",
    "rainbow",
    "neutral",
    "monochrome",
];

/// Parses one of the accepted variant names into the crate's `Variant`.
pub fn parse_variant(value: &str) -> Result<Variant, PaletteError> {
    match value {
        "tonalSpot" => Ok(Variant::TonalSpot),
        "vibrant" => Ok(Variant::Vibrant),
        "expressive" => Ok(Variant::Expressive),
        "fidelity" => Ok(Variant::Fidelity),
        "content" => Ok(Variant::Content),
        "fruitSalad" => Ok(Variant::FruitSalad),
        "rainbow" => Ok(Variant::Rainbow),
        "neutral" => Ok(Variant::Neutral),
        "monochrome" => Ok(Variant::Monochrome),
        _ => Err(PaletteError::InvalidVariant {
            value: value.to_string(),
        }),
    }
}

/// The inverse of [`parse_variant`].
pub fn variant_name(variant: &Variant) -> &'static str {
    match variant {
        Variant::TonalSpot => "tonalSpot",
        Variant::Vibrant => "vibrant",
        Variant::Expressive => "expressive",
        Variant::Fidelity => "fidelity",
        Variant::Content => "content",
        Variant::FruitSalad => "fruitSalad",
        Variant::Rainbow => "rainbow",
        Variant::Neutral => "neutral",
        Variant::Monochrome => "monochrome",
    }
}

/// Parses a `#rrggbb` (or `rrggbb`/`#rgb`/`#rrggbbaa`) seed color.
pub fn parse_seed(value: &str) -> Result<Argb, PaletteError> {
    Argb::from_str(value).map_err(|_| PaletteError::InvalidSeed {
        value: value.to_string(),
    })
}

/// Extracts the Material You seed color from a decoded image: downscale to
/// 128x128 (as material-color-utilities recommends, to bound quantizer
/// work), quantize with Celebi (Wu -> WSMeans), then rank with `Score`. This
/// mirrors the vendored crate's own feature-gated `src/image.rs` chain
/// (`ImageReader::extract_color`) without requiring its `image` feature.
pub fn seed_from_image(image: &image::DynamicImage) -> Argb {
    let rgba = image.to_rgba8();
    let thumbnail = image::imageops::thumbnail(&rgba, 128, 128);

    let pixels: Vec<Argb> = thumbnail
        .pixels()
        .map(|pixel| {
            let [r, g, b, a] = pixel.0;
            Argb::new(a, r, g, b)
        })
        .collect();

    let result = QuantizerCelebi::quantize(&pixels, 128);
    let ranked = Score::score(&result.color_to_count, None, None, None);

    ranked[0]
}

/// Light + dark `Scheme`s generated from a seed color and a variant.
#[derive(Debug)]
pub struct Palette {
    pub light: Scheme,
    pub dark: Scheme,
}

/// Builds the full Material You theme for `seed`/`variant` and keeps only
/// the two color schemes (light, dark); `ThemeBuilder` also produces the
/// raw tonal palettes and custom-color blending, which v1 doesn't need.
pub fn palette(seed: Argb, variant: Variant) -> Palette {
    let theme = ThemeBuilder::with_source(seed).variant(variant).build();

    Palette {
        light: theme.schemes.light,
        dark: theme.schemes.dark,
    }
}

/// One color scheme's roles as lowercase `#rrggbb` strings, camelCase keys.
///
/// Field order matches `material_colors::scheme::Scheme`'s own declaration
/// order (and its `Scheme::new`/`IntoIterator` order) so the JSON key order
/// is stable and traceable to a single upstream source of truth.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemeRoles {
    pub primary: String,
    pub on_primary: String,
    pub primary_container: String,
    pub on_primary_container: String,
    pub inverse_primary: String,
    pub primary_fixed: String,
    pub primary_fixed_dim: String,
    pub on_primary_fixed: String,
    pub on_primary_fixed_variant: String,
    pub secondary: String,
    pub on_secondary: String,
    pub secondary_container: String,
    pub on_secondary_container: String,
    pub secondary_fixed: String,
    pub secondary_fixed_dim: String,
    pub on_secondary_fixed: String,
    pub on_secondary_fixed_variant: String,
    pub tertiary: String,
    pub on_tertiary: String,
    pub tertiary_container: String,
    pub on_tertiary_container: String,
    pub tertiary_fixed: String,
    pub tertiary_fixed_dim: String,
    pub on_tertiary_fixed: String,
    pub on_tertiary_fixed_variant: String,
    pub error: String,
    pub on_error: String,
    pub error_container: String,
    pub on_error_container: String,
    pub surface_dim: String,
    pub surface: String,
    pub surface_tint: String,
    pub surface_bright: String,
    pub surface_container_lowest: String,
    pub surface_container_low: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub surface_container_highest: String,
    pub on_surface: String,
    pub on_surface_variant: String,
    pub outline: String,
    pub outline_variant: String,
    pub inverse_surface: String,
    pub inverse_on_surface: String,
    pub surface_variant: String,
    pub background: String,
    pub on_background: String,
    pub shadow: String,
    pub scrim: String,
}

impl From<&Scheme> for SchemeRoles {
    fn from(scheme: &Scheme) -> Self {
        Self {
            primary: scheme.primary.to_hex_with_pound(),
            on_primary: scheme.on_primary.to_hex_with_pound(),
            primary_container: scheme.primary_container.to_hex_with_pound(),
            on_primary_container: scheme.on_primary_container.to_hex_with_pound(),
            inverse_primary: scheme.inverse_primary.to_hex_with_pound(),
            primary_fixed: scheme.primary_fixed.to_hex_with_pound(),
            primary_fixed_dim: scheme.primary_fixed_dim.to_hex_with_pound(),
            on_primary_fixed: scheme.on_primary_fixed.to_hex_with_pound(),
            on_primary_fixed_variant: scheme.on_primary_fixed_variant.to_hex_with_pound(),
            secondary: scheme.secondary.to_hex_with_pound(),
            on_secondary: scheme.on_secondary.to_hex_with_pound(),
            secondary_container: scheme.secondary_container.to_hex_with_pound(),
            on_secondary_container: scheme.on_secondary_container.to_hex_with_pound(),
            secondary_fixed: scheme.secondary_fixed.to_hex_with_pound(),
            secondary_fixed_dim: scheme.secondary_fixed_dim.to_hex_with_pound(),
            on_secondary_fixed: scheme.on_secondary_fixed.to_hex_with_pound(),
            on_secondary_fixed_variant: scheme.on_secondary_fixed_variant.to_hex_with_pound(),
            tertiary: scheme.tertiary.to_hex_with_pound(),
            on_tertiary: scheme.on_tertiary.to_hex_with_pound(),
            tertiary_container: scheme.tertiary_container.to_hex_with_pound(),
            on_tertiary_container: scheme.on_tertiary_container.to_hex_with_pound(),
            tertiary_fixed: scheme.tertiary_fixed.to_hex_with_pound(),
            tertiary_fixed_dim: scheme.tertiary_fixed_dim.to_hex_with_pound(),
            on_tertiary_fixed: scheme.on_tertiary_fixed.to_hex_with_pound(),
            on_tertiary_fixed_variant: scheme.on_tertiary_fixed_variant.to_hex_with_pound(),
            error: scheme.error.to_hex_with_pound(),
            on_error: scheme.on_error.to_hex_with_pound(),
            error_container: scheme.error_container.to_hex_with_pound(),
            on_error_container: scheme.on_error_container.to_hex_with_pound(),
            surface_dim: scheme.surface_dim.to_hex_with_pound(),
            surface: scheme.surface.to_hex_with_pound(),
            surface_tint: scheme.surface_tint.to_hex_with_pound(),
            surface_bright: scheme.surface_bright.to_hex_with_pound(),
            surface_container_lowest: scheme.surface_container_lowest.to_hex_with_pound(),
            surface_container_low: scheme.surface_container_low.to_hex_with_pound(),
            surface_container: scheme.surface_container.to_hex_with_pound(),
            surface_container_high: scheme.surface_container_high.to_hex_with_pound(),
            surface_container_highest: scheme.surface_container_highest.to_hex_with_pound(),
            on_surface: scheme.on_surface.to_hex_with_pound(),
            on_surface_variant: scheme.on_surface_variant.to_hex_with_pound(),
            outline: scheme.outline.to_hex_with_pound(),
            outline_variant: scheme.outline_variant.to_hex_with_pound(),
            inverse_surface: scheme.inverse_surface.to_hex_with_pound(),
            inverse_on_surface: scheme.inverse_on_surface.to_hex_with_pound(),
            surface_variant: scheme.surface_variant.to_hex_with_pound(),
            background: scheme.background.to_hex_with_pound(),
            on_background: scheme.on_background.to_hex_with_pound(),
            shadow: scheme.shadow.to_hex_with_pound(),
            scrim: scheme.scrim.to_hex_with_pound(),
        }
    }
}

/// Where the seed color came from, as it's written to `palette.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Wallpaper,
    Seed,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Wallpaper => "wallpaper",
            Source::Seed => "seed",
        }
    }
}

/// The full `palette.json` document.
#[derive(Debug, Clone, Serialize)]
pub struct PaletteFile {
    pub version: u32,
    pub source: String,
    pub image: Option<String>,
    pub variant: String,
    pub seed: String,
    pub light: SchemeRoles,
    pub dark: SchemeRoles,
}

/// Assembles the JSON document from a computed [`Palette`] plus the
/// provenance of the seed color.
pub fn build_palette_file(
    source: Source,
    image_path: Option<&Path>,
    variant_name: &str,
    seed: Argb,
    palette: &Palette,
) -> PaletteFile {
    PaletteFile {
        version: 1,
        source: source.as_str().to_string(),
        image: image_path.map(|path| path.to_string_lossy().into_owned()),
        variant: variant_name.to_string(),
        seed: seed.to_hex_with_pound(),
        light: SchemeRoles::from(&palette.light),
        dark: SchemeRoles::from(&palette.dark),
    }
}

/// One variant's light+dark schemes, as carried under `--all-variants`'
/// `variants.<name>` object.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantSchemes {
    pub light: SchemeRoles,
    pub dark: SchemeRoles,
}

/// All nine Material You variants, computed from the same seed color —
/// the `--all-variants` payload. A plain struct (not a `HashMap`/
/// `serde_json::Map`), one named field per variant: serde serializes a
/// struct's fields in declaration order (unlike a map, which `serde_json`
/// would otherwise alphabetize without the crate's `preserve_order`
/// feature, not enabled here) — this is what makes the JSON's `variants`
/// key order match [`VARIANT_NAMES`]'s declared order for free, with no
/// hand-rolled `Serialize` impl or extra dependency.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllVariants {
    pub tonal_spot: VariantSchemes,
    pub vibrant: VariantSchemes,
    pub expressive: VariantSchemes,
    pub fidelity: VariantSchemes,
    pub content: VariantSchemes,
    pub fruit_salad: VariantSchemes,
    pub rainbow: VariantSchemes,
    pub neutral: VariantSchemes,
    pub monochrome: VariantSchemes,
}

/// The full `--all-variants --print` JSON document.
#[derive(Debug, Clone, Serialize)]
pub struct AllVariantsFile {
    pub version: u32,
    pub source: String,
    pub image: Option<String>,
    pub seed: String,
    pub variants: AllVariants,
}

/// Computes all nine variants' light+dark schemes from `seed`. The caller
/// passes in an already-extracted `seed` (image decode + quantize, if a
/// wallpaper source, happens exactly once regardless of how many variants
/// follow — see `main.rs`'s `run`), so building all nine here is just nine
/// cheap `ThemeBuilder` runs from the same source color.
pub fn build_all_variants_file(
    source: Source,
    image_path: Option<&Path>,
    seed: Argb,
) -> AllVariantsFile {
    let schemes_for = |variant: Variant| -> VariantSchemes {
        let computed = palette(seed, variant);
        VariantSchemes {
            light: SchemeRoles::from(&computed.light),
            dark: SchemeRoles::from(&computed.dark),
        }
    };

    AllVariantsFile {
        version: 1,
        source: source.as_str().to_string(),
        image: image_path.map(|path| path.to_string_lossy().into_owned()),
        seed: seed.to_hex_with_pound(),
        variants: AllVariants {
            tonal_spot: schemes_for(Variant::TonalSpot),
            vibrant: schemes_for(Variant::Vibrant),
            expressive: schemes_for(Variant::Expressive),
            fidelity: schemes_for(Variant::Fidelity),
            content: schemes_for(Variant::Content),
            fruit_salad: schemes_for(Variant::FruitSalad),
            rainbow: schemes_for(Variant::Rainbow),
            neutral: schemes_for(Variant::Neutral),
            monochrome: schemes_for(Variant::Monochrome),
        },
    }
}

/// Serializes a [`PaletteFile`]/[`AllVariantsFile`] with stable
/// (declaration-order) keys.
pub fn to_json<T: Serialize>(file: &T) -> Result<String, PaletteError> {
    let mut json = serde_json::to_string_pretty(file)?;
    json.push('\n');
    Ok(json)
}

/// Writes `contents` to `path` atomically: a temp file in the same
/// directory, fsync'd, then renamed over `path`. On any error, `path` is
/// left exactly as it was (the temp file is created under a different name
/// and is only ever renamed onto `path` after it's fully written and
/// synced; on error `tempfile` removes it).
pub fn write_atomically(path: &Path, contents: &[u8]) -> Result<(), PaletteError> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };

    fs::create_dir_all(dir).map_err(|source| PaletteError::CreateDir {
        path: dir.to_path_buf(),
        source,
    })?;

    let mut tmp = tempfile::Builder::new()
        .prefix(".hyprnux-palette-")
        .suffix(".json.tmp")
        .tempfile_in(dir)
        .map_err(|source| PaletteError::Write {
            path: path.to_path_buf(),
            source,
        })?;

    tmp.write_all(contents)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|source| PaletteError::Write {
            path: path.to_path_buf(),
            source,
        })?;

    tmp.persist(path)
        .map_err(|persist_err| PaletteError::Write {
            path: path.to_path_buf(),
            source: persist_err.error,
        })?;

    Ok(())
}

/// Resolves the output path: `--output` wins, then
/// `$XDG_STATE_HOME/hyprnux/palette.json`, the folder `hyprnux-appearance`'s
/// `xdg::base_dir` gives for `xdg_state_home` (the variable as written) and
/// `home`: the variable when it is absolute (an empty or relative one is
/// ignored, as the XDG spec says and as every reader of `palette.json`
/// does), else `home/.local/state` when `home` is absolute. Pure (env/CLI
/// values are passed in) so it never touches the real environment or a
/// real `$HOME` in tests.
pub fn resolve_output_path(
    explicit: Option<&Path>,
    xdg_state_home: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }

    xdg::base_dir(xdg_state_home, home, ".local/state")
        .map(|state_home| state_home.join("hyprnux").join("palette.json"))
}

/// Makes `path` absolute by joining it onto `cwd` if it's relative. Doesn't
/// resolve symlinks or `..` components -- just enough for `palette.json`'s
/// `image` field to carry an absolute path as documented.
pub fn absolutize(path: &Path, cwd: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

/// Where the CLI's seed color comes from, already validated by
/// [`parse_args`] (the wallpaper's readability/decodability is checked
/// later, when it's actually opened).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliSource {
    Wallpaper(PathBuf),
    Seed(String),
}

/// Parsed, validated command-line arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub source: CliSource,
    pub variant: String,
    pub output: Option<PathBuf>,
    pub print: bool,
    /// `--all-variants` — only valid alongside `--print` (see
    /// [`parse_args`]'s validation). When set, `--variant` is parsed (so a
    /// bad value still fails fast) but otherwise unused: every one of the
    /// nine variants is computed from the same seed.
    pub all_variants: bool,
}

/// Parses `hyprnux-palette`'s arguments (excluding argv\[0\]).
///
/// Validates shape and values eagerly: exactly one of `--wallpaper`/`--seed`
/// must be given, `--seed`'s value must parse as a color, and `--variant`
/// (default `tonalSpot`) must be one of the nine known names. Whether a
/// `--wallpaper` path actually exists/decodes is checked later, when it's
/// opened -- that's a runtime failure, not an argument-shape one.
pub fn parse_args<I, S>(args: I) -> Result<Cli, PaletteError>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();

    let mut wallpaper: Option<PathBuf> = None;
    let mut seed: Option<String> = None;
    let mut variant: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut print = false;
    let mut all_variants = false;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_string_lossy().into_owned();

        match arg.as_str() {
            "--wallpaper" => {
                wallpaper = Some(PathBuf::from(next_value(&args, &mut i, "--wallpaper")?))
            }
            "--seed" => {
                seed = Some(
                    next_value(&args, &mut i, "--seed")?
                        .to_string_lossy()
                        .into_owned(),
                )
            }
            "--variant" => {
                variant = Some(
                    next_value(&args, &mut i, "--variant")?
                        .to_string_lossy()
                        .into_owned(),
                )
            }
            "--output" => output = Some(PathBuf::from(next_value(&args, &mut i, "--output")?)),
            "--print" => {
                print = true;
                i += 1;
            }
            "--all-variants" => {
                all_variants = true;
                i += 1;
            }
            other => return Err(PaletteError::Args(format!("unknown argument {other:?}"))),
        }
    }

    if all_variants && !print {
        return Err(PaletteError::Args(
            "--all-variants requires --print".to_string(),
        ));
    }

    let source = match (wallpaper, seed) {
        (Some(_), Some(_)) => {
            return Err(PaletteError::Args(
                "provide either --wallpaper or --seed, not both".to_string(),
            ))
        }
        (Some(path), None) => CliSource::Wallpaper(path),
        (None, Some(value)) => {
            parse_seed(&value)?;
            CliSource::Seed(value)
        }
        (None, None) => {
            return Err(PaletteError::Args(
                "provide one of --wallpaper <path> or --seed '#rrggbb'".to_string(),
            ))
        }
    };

    let variant = variant.unwrap_or_else(|| "tonalSpot".to_string());
    parse_variant(&variant)?;

    Ok(Cli {
        source,
        variant,
        output,
        print,
        all_variants,
    })
}

fn next_value(args: &[OsString], i: &mut usize, flag: &str) -> Result<OsString, PaletteError> {
    let value = args
        .get(*i + 1)
        .cloned()
        .ok_or_else(|| PaletteError::Args(format!("{flag} requires a value")))?;
    *i += 2;
    Ok(value)
}

/// Everything that can go wrong, each with a one-line message for stderr.
#[derive(Debug, thiserror::Error)]
pub enum PaletteError {
    #[error("{0}")]
    Args(String),

    #[error("invalid seed color {value:?}: expected a hex color like #4d8feb")]
    InvalidSeed { value: String },

    #[error(
        "unknown variant {value:?}: expected one of tonalSpot, vibrant, expressive, fidelity, \
         content, fruitSalad, rainbow, neutral, monochrome"
    )]
    InvalidVariant { value: String },

    #[error("failed to decode wallpaper image {path}: {source}", path = path.display())]
    ImageDecode {
        path: PathBuf,
        source: image::ImageError,
    },

    #[error(
        "could not determine an output path: pass --output, or set an absolute $XDG_STATE_HOME or $HOME"
    )]
    NoOutputPath,

    #[error("failed to create directory {path}: {source}", path = path.display())]
    CreateDir {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to write {path}: {source}", path = path.display())]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("failed to serialize palette: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names this CLI accepts are the variant list every reader
    /// of `palette.json` uses, in the same order.
    #[test]
    fn variant_names_match_the_appearance_variants() {
        let appearance: Vec<&str> = hyprnux_appearance::appearance::ColorSchemeVariant::ALL
            .iter()
            .map(|variant| variant.name())
            .collect();
        assert_eq!(VARIANT_NAMES.to_vec(), appearance);
    }
    use material_colors::hct::Hct;

    // --- variant round-trip -------------------------------------------------

    #[test]
    fn every_variant_name_round_trips() {
        for name in VARIANT_NAMES {
            let variant = parse_variant(name).expect("known variant name should parse");
            assert_eq!(variant_name(&variant), name);
        }
    }

    #[test]
    fn parse_variant_rejects_unknown() {
        // `Variant` (the Ok side) doesn't implement `Debug` upstream, so
        // `unwrap_err()` isn't available here -- match instead.
        assert!(matches!(
            parse_variant("TonalSpot"),
            Err(PaletteError::InvalidVariant { .. })
        ));
    }

    // --- seed parsing --------------------------------------------------------

    #[test]
    fn parse_seed_accepts_hex_with_and_without_pound() {
        assert_eq!(
            parse_seed("#4d8feb").unwrap().to_hex_with_pound(),
            "#4d8feb"
        );
        assert_eq!(parse_seed("4D8FEB").unwrap().to_hex_with_pound(), "#4d8feb");
    }

    #[test]
    fn parse_seed_rejects_bad_hex() {
        let err = parse_seed("not-a-color").unwrap_err();
        assert!(matches!(err, PaletteError::InvalidSeed { .. }));
    }

    // --- seed extraction from images -----------------------------------------

    /// Standard HSL hue, in degrees, independent of the crate's own HCT hue
    /// -- used only to sanity-check "blue in, blue-ish out" without
    /// coupling the test to the algorithm it's checking.
    fn hsl_hue_degrees(r: u8, g: u8, b: u8) -> f64 {
        let (r, g, b) = (
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        if delta == 0.0 {
            return 0.0;
        }

        let hue = if max == r {
            60.0 * (((g - b) / delta) % 6.0)
        } else if max == g {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };

        if hue < 0.0 {
            hue + 360.0
        } else {
            hue
        }
    }

    fn circular_hue_diff(a: f64, b: f64) -> f64 {
        let diff = (a - b).abs() % 360.0;
        diff.min(360.0 - diff)
    }

    fn solid_image(width: u32, height: u32, rgb: [u8; 3]) -> image::DynamicImage {
        let [r, g, b] = rgb;
        let buffer = image::RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, 255]));
        image::DynamicImage::ImageRgba8(buffer)
    }

    #[test]
    fn seed_from_solid_blue_image_is_blue_ish() {
        let input = [30u8, 60, 220];
        let image = solid_image(64, 64, input);

        let seed = seed_from_image(&image);

        let input_hue = hsl_hue_degrees(input[0], input[1], input[2]);
        let seed_hue = hsl_hue_degrees(seed.red, seed.green, seed.blue);

        assert!(
            circular_hue_diff(input_hue, seed_hue) <= 15.0,
            "expected seed hue near {input_hue} degrees, got {seed_hue} degrees ({seed})"
        );
    }

    #[test]
    fn seed_from_majority_red_minority_green_follows_scoring() {
        // 70 red pixels, 30 green pixels, in a 10x10 image (100 px total).
        // `Score::score`'s hue-excited-proportion weighting (weighted 0.7)
        // dominates the fixed per-color chroma term for two hues this far
        // apart (~120 degrees, comfortably above the widest 90-degree
        // dedup window), so the majority color's much larger proportion
        // wins the ranking even though pure green has slightly higher HCT
        // chroma than pure red. Asserted against the actual algorithm
        // output, not hand-computed HCT math.
        let width = 10;
        let height = 10;
        let buffer = image::ImageBuffer::from_fn(width, height, |x, y| {
            let index = y * width + x;
            if index < 70 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 255, 0, 255])
            }
        });
        let image = image::DynamicImage::ImageRgba8(buffer);

        let seed = seed_from_image(&image);

        assert_eq!(
            seed,
            Argb::from_u32(0xffff0000),
            "expected pure red to win, got {seed}"
        );
    }

    #[test]
    fn seed_from_grayscale_image_falls_back_to_google_blue() {
        // A flat gray has ~0 HCT chroma, so `Score::score`'s CUTOFF_CHROMA
        // filter drops it entirely, leaving no candidates -- exactly the
        // "no colors available" path upstream documents, which falls back
        // to Google Blue (0xff4285f4).
        let image = solid_image(64, 64, [128, 128, 128]);

        let seed = seed_from_image(&image);

        assert_eq!(seed, Argb::from_u32(0xff4285f4));
    }

    #[test]
    fn hct_hue_of_extracted_blue_seed_is_actually_blue() {
        // Cross-check with the crate's own HCT hue (not just HSL): blue
        // sits around 265-285 degrees in HCT space.
        let image = solid_image(64, 64, [0, 0, 255]);
        let seed = seed_from_image(&image);
        // `Hct` also has an inherent `from(hue, chroma, tone)`, which
        // shadows the `From<Argb>` impl at the `Hct::from(...)` call site --
        // spell it out fully to reach the trait method.
        let hue = <Hct as From<Argb>>::from(seed).get_hue();

        assert!(
            (250.0..=300.0).contains(&hue),
            "unexpected HCT hue {hue} for {seed}"
        );
    }

    // --- palette determinism -------------------------------------------------

    #[test]
    fn palette_for_seed_4d8feb_tonal_spot_is_stable() {
        let seed = parse_seed("#4d8feb").unwrap();
        let result = palette(seed, Variant::TonalSpot);

        let light = SchemeRoles::from(&result.light);
        let dark = SchemeRoles::from(&result.dark);

        // Snapshotted from a real run of this implementation
        // (`cargo run -- --seed '#4d8feb' --variant tonalSpot --print`).
        assert_eq!(light.primary, "#3f5f90");
        assert_eq!(light.on_primary, "#ffffff");
        assert_eq!(light.primary_container, "#d6e3ff");
        assert_eq!(light.surface, "#f9f9ff");
        assert_eq!(dark.primary, "#a8c8ff");
        assert_eq!(dark.on_primary, "#06305f");
        assert_eq!(dark.primary_container, "#254777");
        assert_eq!(dark.surface, "#111318");
    }

    // --- JSON shape -----------------------------------------------------------

    #[test]
    fn to_json_key_order_and_shape() {
        let seed = parse_seed("#4d8feb").unwrap();
        let result = palette(seed, Variant::TonalSpot);
        let file = build_palette_file(Source::Seed, None, "tonalSpot", seed, &result);

        let json = to_json(&file).unwrap();
        // Match on the `"key":` form, not just `"key"` -- `"source": "seed"`
        // would otherwise make the *value* "seed" look like the "seed" key.
        let version_at = json.find("\"version\":").unwrap();
        let source_at = json.find("\"source\":").unwrap();
        let image_at = json.find("\"image\":").unwrap();
        let variant_at = json.find("\"variant\":").unwrap();
        let seed_at = json.find("\"seed\":").unwrap();
        let light_at = json.find("\"light\":").unwrap();
        let dark_at = json.find("\"dark\":").unwrap();

        assert!(version_at < source_at);
        assert!(source_at < image_at);
        assert!(image_at < variant_at);
        assert!(variant_at < seed_at);
        assert!(seed_at < light_at);
        assert!(light_at < dark_at);

        assert!(json.contains("\"image\": null"));
        assert!(json.contains("\"onPrimary\""));
        assert!(json.contains("\"primaryContainer\""));
    }

    // --- `--all-variants` ---------------------------------------------

    #[test]
    fn all_variants_file_computes_every_variant_from_one_seed() {
        let seed = parse_seed("#4d8feb").unwrap();
        let file = build_all_variants_file(Source::Seed, None, seed);

        // The known-good tonalSpot snapshot (same seed as
        // `palette_for_seed_4d8feb_tonal_spot_is_stable`) matches exactly —
        // computing "all variants" must not change any individual variant's
        // own result.
        assert_eq!(file.variants.tonal_spot.light.primary, "#3f5f90");
        assert_eq!(file.variants.tonal_spot.dark.primary, "#a8c8ff");

        // A different variant genuinely differs (sanity: not just the same
        // scheme copy-pasted nine times).
        assert_ne!(
            file.variants.tonal_spot.light.primary,
            file.variants.vibrant.light.primary
        );
        assert_ne!(
            file.variants.tonal_spot.light.primary,
            file.variants.monochrome.light.primary
        );
    }

    #[test]
    fn all_variants_json_key_order_top_level_and_within_variants() {
        let seed = parse_seed("#4d8feb").unwrap();
        let file = build_all_variants_file(Source::Wallpaper, Some(Path::new("/wall.png")), seed);
        let json = to_json(&file).unwrap();

        let version_at = json.find("\"version\":").unwrap();
        let source_at = json.find("\"source\":").unwrap();
        let image_at = json.find("\"image\":").unwrap();
        let seed_at = json.find("\"seed\":").unwrap();
        let variants_at = json.find("\"variants\":").unwrap();
        assert!(version_at < source_at);
        assert!(source_at < image_at);
        assert!(image_at < seed_at);
        assert!(seed_at < variants_at);
        // No singular top-level `"variant"` field in this shape.
        assert!(!json.contains("\"variant\":"));

        // Within `variants`, keys follow `VARIANT_NAMES`'s declared order.
        let mut last = variants_at;
        for name in VARIANT_NAMES {
            let key = format!("\"{name}\":");
            let at = json.find(&key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(at > last, "{name} out of order in: {json}");
            last = at;
        }
    }

    #[test]
    fn all_variants_requires_print() {
        let err = parse_args(args(&["--seed", "#4d8feb", "--all-variants"])).unwrap_err();
        assert!(matches!(err, PaletteError::Args(_)));
    }

    #[test]
    fn all_variants_with_print_parses() {
        let cli = parse_args(args(&["--seed", "#4d8feb", "--all-variants", "--print"])).unwrap();
        assert!(cli.all_variants);
        assert!(cli.print);
    }

    // --- atomic write ---------------------------------------------------------

    #[test]
    fn write_atomically_creates_file_and_leaves_no_temp_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("palette.json");

        write_atomically(&path, b"{}\n").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "{}\n");

        let entries: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("palette.json")]);
    }

    #[test]
    fn write_atomically_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("palette.json");

        write_atomically(&path, b"old").unwrap();
        write_atomically(&path, b"new").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn write_atomically_creates_missing_parent_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("dir").join("palette.json");

        write_atomically(&path, b"{}").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    }

    // --- output path resolution ------------------------------------------------

    #[test]
    fn resolve_output_path_prefers_explicit() {
        let explicit = PathBuf::from("/explicit/palette.json");
        let resolved = resolve_output_path(
            Some(&explicit),
            Some(Path::new("/xdg/state")),
            Some(Path::new("/home/user")),
        );
        assert_eq!(resolved, Some(explicit));
    }

    #[test]
    fn resolve_output_path_falls_back_to_xdg_state_home() {
        let resolved = resolve_output_path(
            None,
            Some(Path::new("/xdg/state")),
            Some(Path::new("/home/user")),
        );
        assert_eq!(
            resolved,
            Some(PathBuf::from("/xdg/state/hyprnux/palette.json"))
        );
    }

    #[test]
    fn resolve_output_path_falls_back_to_home() {
        let resolved = resolve_output_path(None, None, Some(Path::new("/home/user")));
        assert_eq!(
            resolved,
            Some(PathBuf::from(
                "/home/user/.local/state/hyprnux/palette.json"
            ))
        );
    }

    #[test]
    fn resolve_output_path_ignores_an_empty_or_relative_xdg_state_home() {
        for value in ["", "rel/state", "./state"] {
            assert_eq!(
                resolve_output_path(None, Some(Path::new(value)), Some(Path::new("/home/user"))),
                Some(PathBuf::from(
                    "/home/user/.local/state/hyprnux/palette.json"
                )),
                "{value:?}"
            );
            assert_eq!(
                resolve_output_path(None, Some(Path::new(value)), None),
                None
            );
        }
    }

    #[test]
    fn resolve_output_path_ignores_a_relative_home() {
        assert_eq!(
            resolve_output_path(None, None, Some(Path::new("rel/home"))),
            None
        );
    }

    #[test]
    fn resolve_output_path_none_when_nothing_available() {
        assert_eq!(resolve_output_path(None, None, None), None);
    }

    #[test]
    fn absolutize_leaves_absolute_paths_alone() {
        let path = Path::new("/already/absolute.png");
        assert_eq!(absolutize(path, Path::new("/cwd")), path);
    }

    #[test]
    fn absolutize_joins_relative_paths_onto_cwd() {
        let path = Path::new("wallpaper.png");
        assert_eq!(
            absolutize(path, Path::new("/home/user")),
            PathBuf::from("/home/user/wallpaper.png")
        );
    }

    // --- CLI argument parsing ---------------------------------------------------

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn parse_args_wallpaper_happy_path() {
        let cli = parse_args(args(&[
            "--wallpaper",
            "/wall.png",
            "--variant",
            "vibrant",
            "--output",
            "/out/palette.json",
        ]))
        .unwrap();

        assert_eq!(cli.source, CliSource::Wallpaper(PathBuf::from("/wall.png")));
        assert_eq!(cli.variant, "vibrant");
        assert_eq!(cli.output, Some(PathBuf::from("/out/palette.json")));
        assert!(!cli.print);
    }

    #[test]
    fn parse_args_seed_happy_path_defaults() {
        let cli = parse_args(args(&["--seed", "#4d8feb"])).unwrap();

        assert_eq!(cli.source, CliSource::Seed("#4d8feb".to_string()));
        assert_eq!(cli.variant, "tonalSpot");
        assert_eq!(cli.output, None);
        assert!(!cli.print);
    }

    #[test]
    fn parse_args_print_flag() {
        let cli = parse_args(args(&["--seed", "#4d8feb", "--print"])).unwrap();
        assert!(cli.print);
    }

    #[test]
    fn parse_args_errors_when_neither_source_given() {
        let err = parse_args(args(&["--print"])).unwrap_err();
        assert!(matches!(err, PaletteError::Args(_)));
    }

    #[test]
    fn parse_args_errors_when_both_sources_given() {
        let err = parse_args(args(&["--wallpaper", "/wall.png", "--seed", "#4d8feb"])).unwrap_err();
        assert!(matches!(err, PaletteError::Args(_)));
    }

    #[test]
    fn parse_args_errors_on_bad_seed() {
        let err = parse_args(args(&["--seed", "not-a-color"])).unwrap_err();
        assert!(matches!(err, PaletteError::InvalidSeed { .. }));
    }

    #[test]
    fn parse_args_errors_on_bad_variant() {
        let err = parse_args(args(&["--seed", "#4d8feb", "--variant", "bogus"])).unwrap_err();
        assert!(matches!(err, PaletteError::InvalidVariant { .. }));
    }

    #[test]
    fn parse_args_errors_on_unknown_flag() {
        let err = parse_args(args(&["--seed", "#4d8feb", "--bogus"])).unwrap_err();
        assert!(matches!(err, PaletteError::Args(_)));
    }

    #[test]
    fn parse_args_errors_when_flag_missing_value() {
        let err = parse_args(args(&["--seed"])).unwrap_err();
        assert!(matches!(err, PaletteError::Args(_)));
    }
}
