//! `iced::Color`-typed wrapper around `hyprnux_appearance::appearance::
//! palette` — the data model (`SchemeRoles`/`Palette`/`PaletteSource`/
//! `PalettePreviews`), the on-disk parsing (`load_palette`/
//! `load_palette_from`/`parse_all_variants_json`) and `palette_path` all
//! live there (none of it needs `iced`; the color type is generic, see that
//! module's own doc). This module keeps only what's reached through an
//! `iced::Task`: [`PreviewSource`], [`load_previews`], and the subprocess
//! runner behind it.
//!
//! See this crate's `appearance.rs` module doc for the full split.

use std::path::{Path, PathBuf};
use std::process::Command;

use iced::futures::channel::oneshot;
use iced::{Color, Task};

use super::{format_hex_color, from_rgba};

/// This crate's concrete role set — `hyprnux_appearance::appearance::
/// palette::SchemeRoles<Rgba>` instantiated with `iced::Color`.
pub type SchemeRoles = hyprnux_appearance::appearance::palette::SchemeRoles<Color>;

/// This crate's concrete palette — `hyprnux_appearance::appearance::
/// palette::Palette<Rgba>` instantiated with `iced::Color`.
pub type Palette = hyprnux_appearance::appearance::palette::Palette<Color>;

pub use hyprnux_appearance::appearance::palette::PaletteSource;

/// This crate's concrete variant previews — `hyprnux_appearance::appearance::
/// palette::PalettePreviews<Rgba>` instantiated with `iced::Color`.
pub type PalettePreviews = hyprnux_appearance::appearance::palette::PalettePreviews<Color>;

/// `$XDG_STATE_HOME/hyprnux/palette.json`, `None` with no home folder
/// known — see [`hyprnux_appearance::appearance::palette::palette_path`].
pub fn palette_path() -> Option<PathBuf> {
    hyprnux_appearance::appearance::palette::palette_path()
}

/// The file [`load_palette`] reads: [`palette_path`], or
/// `HYPRNUX_PALETTE_FILE` when set (QA); `None` with neither — see
/// [`hyprnux_appearance::appearance::palette::palette_source_path`].
pub fn palette_source_path() -> Option<PathBuf> {
    hyprnux_appearance::appearance::palette::palette_source_path()
}

/// Loads and parses [`palette_path`] (or `HYPRNUX_PALETTE_FILE`, if set) —
/// see [`hyprnux_appearance::appearance::palette::load_palette`] for exactly
/// which malformed shapes degrade to `None` versus per-field. Converts the
/// core crate's `Rgba`-typed result to this crate's own `iced::Color`.
pub fn load_palette() -> Option<Palette> {
    hyprnux_appearance::appearance::palette::load_palette().map(|p| p.map_colors(from_rgba))
}

/// The pure, path-in half of [`load_palette`] — see
/// [`hyprnux_appearance::appearance::palette::load_palette_from`].
pub fn load_palette_from(path: &Path) -> Option<Palette> {
    hyprnux_appearance::appearance::palette::load_palette_from(path)
        .map(|p| p.map_colors(from_rgba))
}

/// Parses `hyprnux-palette --all-variants --print`'s stdout — see
/// [`hyprnux_appearance::appearance::palette::parse_all_variants_json`].
pub fn parse_all_variants_json(text: &str) -> Option<PalettePreviews> {
    hyprnux_appearance::appearance::palette::parse_all_variants_json(text)
        .map(|p| p.map_colors(from_rgba))
}

// ============================================================================
// Variant previews — the `iced::Task`-returning subprocess runner.
// Stays here (not in `hyprnux-appearance`): only reached through
// `load_previews`, which needs `iced::Task`/a background thread, and calls
// `hyprnux-palette` as a subprocess rather than computing anything itself.
// ============================================================================

/// Where [`load_previews`] should seed the preview computation from — the
/// same two choices `hyprnux-palette`'s own `--wallpaper`/`--seed` CLI
/// flags accept.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewSource {
    Wallpaper(PathBuf),
    Seed(Color),
}

/// `HYPRNUX_PALETTE_BIN` — the `hyprnux-palette` binary [`load_previews`]
/// shells out to. Set by the showcase (dev/QA convenience, pointing at a
/// sibling `target/release/hyprnux-palette` build) before iced starts, same
/// convention as [`super::system_theme`]'s env-var overrides. Read by a
/// debug build only: a variable that picks which program runs has no place
/// in a release build, which always runs [`INSTALLED_PALETTE_BIN`].
#[cfg_attr(not(debug_assertions), allow(dead_code))]
const PALETTE_BIN_OVERRIDE_ENV: &str = "HYPRNUX_PALETTE_BIN";

/// Where the `hyprnux-palette` package installs the binary: what a release
/// build runs, never looked up on `$PATH`.
const INSTALLED_PALETTE_BIN: &str = "/usr/bin/hyprnux-palette";

/// The override's value: [`PALETTE_BIN_OVERRIDE_ENV`] in a debug build,
/// nothing in a release build.
#[cfg(debug_assertions)]
fn palette_override() -> Option<std::ffi::OsString> {
    std::env::var_os(PALETTE_BIN_OVERRIDE_ENV)
}

#[cfg(not(debug_assertions))]
fn palette_override() -> Option<std::ffi::OsString> {
    None
}

/// The binary to run for `override_`: that program if there is one, else
/// the installed one.
fn pick_palette_binary(override_: Option<std::ffi::OsString>) -> PathBuf {
    override_
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(INSTALLED_PALETTE_BIN))
}

/// Resolves the `hyprnux-palette` binary [`load_previews`] shells out to —
/// [`PALETTE_BIN_OVERRIDE_ENV`] in a debug build when set, else
/// [`INSTALLED_PALETTE_BIN`].
fn palette_binary() -> PathBuf {
    pick_palette_binary(palette_override())
}

/// The blocking half of [`load_previews`]: runs `hyprnux-palette
/// --all-variants --print` (plus `--wallpaper`/`--seed`, from `source`) and
/// parses its stdout. `None` — with exactly one `eprintln!` line, never a
/// panic — for a missing binary, a non-zero exit, or unparsable output; see
/// each branch below for which.
fn run_all_variants(source: &PreviewSource) -> Option<PalettePreviews> {
    let bin = palette_binary();
    let mut command = Command::new(&bin);
    command.arg("--all-variants").arg("--print");
    match source {
        PreviewSource::Wallpaper(path) => {
            command.arg("--wallpaper").arg(path);
        }
        PreviewSource::Seed(color) => {
            command.arg("--seed").arg(format_hex_color(*color));
        }
    }

    let output = match command.output() {
        Ok(output) => output,
        Err(error) => {
            eprintln!(
                "hyprnux-ui: could not run {bin} --all-variants --print: {error} (install the \
                 hyprnux-palette package)",
                bin = bin.display()
            );
            return None;
        }
    };

    if !output.status.success() {
        eprintln!(
            "hyprnux-ui: {bin} --all-variants --print exited with {status}: {stderr}",
            bin = bin.display(),
            status = output.status,
            stderr = String::from_utf8_lossy(&output.stderr).trim()
        );
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let previews = parse_all_variants_json(&stdout);
    if previews.is_none() {
        eprintln!(
            "hyprnux-ui: could not parse {bin} --all-variants --print output",
            bin = bin.display()
        );
    }
    previews
}

/// Loads every Material You variant's preview from `source` — the data
/// behind `components::palette_variant_grid`. Runs `hyprnux-palette
/// --all-variants --print` on a background `std::thread` (never blocking
/// iced's own executor/render thread — the same "spawn a plain OS thread,
/// hand the result back through a channel" shape [`super::system_theme`]
/// uses for its own subscription, except this resolves exactly once rather
/// than watching anything) and resolves once the child exits. See
/// [`run_all_variants`] for exactly what degrades to `None`.
pub fn load_previews(source: PreviewSource) -> Task<Option<PalettePreviews>> {
    let (sender, receiver) = oneshot::channel();

    std::thread::spawn(move || {
        let result = run_all_variants(&source);
        // The receiving `Task` may have been dropped (e.g. the page that
        // requested it was already replaced) — a failed send is harmless,
        // there is simply nothing left to resolve.
        let _ = sender.send(result);
    });

    Task::future(async move { receiver.await.ok().flatten() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The showcase's own QA fixtures (`examples/showcase/fixtures/
    /// palette-{orange,teal}.json`) parse as real, fully-usable
    /// palettes through this crate's own `load_palette_from` wrapper —
    /// catches a fixture that's drifted into invalid/malformed JSON without
    /// needing to launch the showcase itself. The pure parsing behavior
    /// itself (malformed JSON, wrong version, missing `primary`, degrading
    /// fields, …) is exercised by `hyprnux_appearance::appearance::
    /// palette`'s own tests; this just proves the `Rgba -> iced::Color` wrapper doesn't break it.
    #[test]
    fn showcase_fixtures_parse_as_valid_palettes() {
        for name in ["palette-orange.json", "palette-teal.json"] {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("examples/showcase/fixtures")
                .join(name);
            let palette = load_palette_from(&path)
                .unwrap_or_else(|| panic!("{name} should parse as a valid palette"));
            assert_ne!(palette.light.primary, palette.dark.primary);
        }
    }

    // `ScratchDir` is `hyprnux_appearance::testing`, built on Linux only.
    #[cfg(target_os = "linux")]
    #[test]
    fn env_override_points_load_palette_at_a_fixture() {
        use hyprnux_appearance::testing::ScratchDir;

        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let scratch = ScratchDir::new("hyprnux-ui-palette-env-override");
        let path = scratch.path().join("palette.json");
        std::fs::write(
            &path,
            r##"{"version": 1, "light": {"primary": "#8B5000"}, "dark": {"primary": "#FFB870"}}"##,
        )
        .unwrap();

        unsafe { std::env::set_var("HYPRNUX_PALETTE_FILE", &path) };
        let palette = load_palette().expect("env override is read");
        assert_eq!(palette.light.primary, to_rgba_check("#8B5000"));
        unsafe { std::env::remove_var("HYPRNUX_PALETTE_FILE") };
    }

    #[cfg(target_os = "linux")]
    fn to_rgba_check(hex: &str) -> Color {
        crate::appearance::parse_hex_color(hex).unwrap()
    }

    #[cfg(debug_assertions)]
    #[test]
    fn run_all_variants_missing_binary_is_none_not_a_panic() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        unsafe {
            std::env::set_var(
                PALETTE_BIN_OVERRIDE_ENV,
                "/nonexistent-hyprnux-palette-binary",
            )
        };
        let result = run_all_variants(&PreviewSource::Seed(Color::WHITE));
        unsafe { std::env::remove_var(PALETTE_BIN_OVERRIDE_ENV) };
        assert_eq!(result, None);
    }

    /// No override means the installed path, never a `$PATH` lookup.
    #[test]
    fn no_override_runs_the_installed_binary() {
        assert_eq!(
            pick_palette_binary(None),
            PathBuf::from("/usr/bin/hyprnux-palette")
        );
        assert_eq!(
            pick_palette_binary(Some("/x/palette".into())),
            PathBuf::from("/x/palette")
        );
    }

    /// A release build ignores the variable, even set.
    #[cfg(not(debug_assertions))]
    #[test]
    fn a_release_build_ignores_the_override_variable() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe { std::env::set_var(PALETTE_BIN_OVERRIDE_ENV, "/elsewhere/palette") };
        let bin = palette_binary();
        unsafe { std::env::remove_var(PALETTE_BIN_OVERRIDE_ENV) };
        assert_eq!(bin, PathBuf::from("/usr/bin/hyprnux-palette"));
    }
}
