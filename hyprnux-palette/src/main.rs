//! `hyprnux-palette`: computes a Material You color palette from a wallpaper
//! image or a seed color, and writes it to `palette.json` (or stdout with
//! `--print`). See `README.md` for the full CLI and file format.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hyprnux_appearance::xdg;

use hyprnux_palette::{
    absolutize, build_all_variants_file, build_palette_file, palette, parse_args, parse_seed,
    parse_variant, resolve_output_path, seed_from_image, to_json, write_atomically, CliSource,
    PaletteError, Source,
};

fn main() -> ExitCode {
    match run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("hyprnux-palette: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), PaletteError> {
    let cli = parse_args(args)?;
    let variant = parse_variant(&cli.variant)?;

    let (source, image_path, seed) = match &cli.source {
        CliSource::Wallpaper(path) => {
            let image = image::open(path).map_err(|source| PaletteError::ImageDecode {
                path: path.clone(),
                source,
            })?;
            let seed = seed_from_image(&image);
            let cwd = std::env::current_dir().unwrap_or_default();
            (Source::Wallpaper, Some(absolutize(path, &cwd)), seed)
        }
        CliSource::Seed(value) => (Source::Seed, None, parse_seed(value)?),
    };

    let json = if cli.all_variants {
        // `parse_args` already guarantees `cli.print` is set whenever
        // `all_variants` is — see its validation.
        let file = build_all_variants_file(source, image_path.as_deref(), seed);
        to_json(&file)?
    } else {
        let computed = palette(seed, variant);
        let file = build_palette_file(source, image_path.as_deref(), &cli.variant, seed, &computed);
        to_json(&file)?
    };

    if cli.print {
        io::stdout()
            .write_all(json.as_bytes())
            .map_err(|source| PaletteError::Write {
                path: PathBuf::from("<stdout>"),
                source,
            })?;
        return Ok(());
    }

    let xdg_state_home = std::env::var_os(xdg::STATE_HOME_ENV);
    let home = xdg::home_dir();
    let output = resolve_output_path(
        cli.output.as_deref(),
        xdg_state_home.as_deref().map(Path::new),
        home.as_deref(),
    )
    .ok_or(PaletteError::NoOutputPath)?;

    write_atomically(&output, json.as_bytes())
}
