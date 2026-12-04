//! `hyprnux-desktop-sync`: reads `{"appearance": ..., "dark": ..., "palette":
//! ..., "zenProfiles": ..., "hyprlandCursor": ..., "glass": ..., "x11Scale":
//! ..., "screenScales": ..., "xwaylandZeroScaling": ...}` from stdin, prints
//! `{"ops": [...]}` to stdout.
//! With `--theme-values` it prints the values contract JSON instead.
//! With `--config` it prints the desktop sync's own settings, resolved
//! from their layers (it only reads: no command runs the move), and
//! with `--apply-system` it writes the system plan to `/etc`: the
//! only two modes that read or write settings files.
//! See `README.md` for the full contract; `hyprnux_desktop_sync::generate_from`
//! does all the actual work, this binary is just its stdin/stdout wrapper
//! plus the two pieces of real I/O `generate_from` itself can't do (it's
//! pure): loading the palette file and discovering Zen profiles when the
//! caller doesn't hand them over directly.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hyprnux_appearance::appearance::palette::{load_palette, parse_palette_value, Palette};
use hyprnux_desktop_sync::{
    generate_from, parse_zen_profiles_ini, Inputs, ThemeValues, X11Scale, X11ScaleMode,
};

const USAGE: &str = "Usage: hyprnux-desktop-sync < request.json\n\
       hyprnux-desktop-sync --theme-values < request.json\n\
Reads {\"appearance\": <object>, \"dark\": true|false|null, \"palette\": <object>|null, \"zenProfiles\": [<string>, ...], \"hyprlandCursor\": true|false, \"motionBounce\": \"none\"|\"subtle\"|\"strong\", \"glass\": true|false, \"x11Scale\": {\"mode\": \"auto\"}|{\"mode\": \"fixed\", \"value\": <number>}|null, \"screenScales\": [<number>, ...], \"xwaylandZeroScaling\": true|false} from stdin (palette/zenProfiles absent: loaded/discovered from disk; hyprlandCursor absent: false; motionBounce absent or another value: no motion block; glass absent: true; x11Scale absent or null: no Xft.dpi; screenScales absent: none; xwaylandZeroScaling absent: true).\n\
Prints {\"ops\": [...]} to stdout, or with --theme-values the values contract JSON (dark, zenProfiles and the X11 keys ignored).\n\
\n\
       hyprnux-desktop-sync --config [--root <dir>]\n\
Prints {\"desktopSync\": <object>, \"files\": [<path>, ...]}: the settings resolved from the built-in defaults, /etc/hyprnux-shell/config.json, /etc/hyprnux/desktop-sync.json, ~/.config/hyprnux-shell/config.json and ~/.config/hyprnux/desktop-sync.json (the desktopSync key of each shell config; a later file wins), and the four files to watch. It only reads: no file is written. A missing file adds nothing. A file that is there but cannot be read or is not valid JSON fails the command: exit 3, the file named on stderr, nothing on stdout.\n\
\n\
       hyprnux-desktop-sync --apply-system [--dry-run] [--root <dir>] < request.json\n\
Reads the same request as the generator and writes the system plan for every account (/etc/gtk-3.0/settings.ini, /etc/gtk-4.0/settings.ini, /etc/dconf/db/local.d/50-hyprnux, /etc/dconf/profile/user), then runs dconf update. enabled and targets come from /etc alone. Must run as root; it never elevates itself. --dry-run prints the plan and writes nothing. Prints the plan as JSON. An /etc settings file that cannot be used refuses it, --dry-run too: exit 3, nothing written.\n\
--root <dir> reads and writes the /etc files under <dir> instead of /.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut theme_values = false;
    match args.first() {
        Some(first) if first == "--config" => {
            return match command_options(&args[1..], false) {
                Some((root, _)) => config_command(&root),
                None => usage_error(),
            }
        }
        Some(first) if first == "--apply-system" => {
            return match command_options(&args[1..], true) {
                Some((root, dry_run)) => apply_system_command(&root, dry_run),
                None => usage_error(),
            }
        }
        _ => {}
    }
    match args.as_slice() {
        [] => {}
        [only] if only == "--theme-values" => theme_values = true,
        [only] if only == "--help" || only == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => return usage_error(),
    }

    let mut input = String::new();
    if let Err(err) = io::stdin().read_to_string(&mut input) {
        eprintln!("hyprnux-desktop-sync: failed to read stdin: {err}");
        return fail();
    }

    let request: serde_json::Value = match serde_json::from_str(&input) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("hyprnux-desktop-sync: invalid JSON on stdin: {err}");
            return fail();
        }
    };

    let Some(request) = request.as_object() else {
        eprintln!("hyprnux-desktop-sync: expected a JSON object on stdin");
        return fail();
    };

    let dark = match request.get("dark") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Bool(dark)) => Some(*dark),
        Some(_) => {
            eprintln!("hyprnux-desktop-sync: \"dark\" must be true, false, or null");
            return fail();
        }
    };

    let appearance = request
        .get("appearance")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));

    // `palette`/`zenProfiles` are optional conveniences: absent, this binary
    // does the one piece of real I/O `generate_from` itself can't (it's
    // pure) — load the palette file / read `~/.zen/profiles.ini`. Present
    // but `null` or wrong-typed is an explicit "none", not a request to
    // fall back to disk (same convention as `dark: null` above).
    let palette: Option<Palette> = match request.get("palette") {
        None => load_palette(),
        Some(serde_json::Value::Null) => None,
        Some(value) => parse_palette_value(value),
    };

    // Whether the compositor gives windows glass (hyprglass loaded). The
    // shell reports it; absent means the shipped desktop, which has it.
    let glass_capable = match request.get("glass") {
        None => true,
        Some(serde_json::Value::Bool(glass)) => *glass,
        Some(_) => {
            eprintln!("hyprnux-desktop-sync: \"glass\" must be true or false");
            return fail();
        }
    };

    if theme_values {
        let values = ThemeValues::resolve(&appearance, palette.as_ref(), glass_capable);
        if let Err(err) = write!(io::stdout(), "{}", values.to_json_string()) {
            eprintln!("hyprnux-desktop-sync: failed to write stdout: {err}");
            return fail();
        }
        return ExitCode::SUCCESS;
    }

    let zen_profiles: Vec<String> = match request.get("zenProfiles") {
        None => discover_zen_profiles(),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(_) => Vec::new(),
    };

    // Whether desktop.lua sets Hyprland's cursor. Anything but
    // `true`: no.
    let hyprland_cursor = request
        .get("hyprlandCursor")
        .and_then(serde_json::Value::as_bool)
        == Some(true);

    let x11 = match x11_scale(request) {
        Ok(x11) => x11,
        Err(message) => {
            eprintln!("hyprnux-desktop-sync: {message}");
            return fail();
        }
    };

    let ops = generate_from(&Inputs {
        appearance: &appearance,
        dark,
        palette: palette.as_ref(),
        zen_profiles: &zen_profiles,
        hyprland_cursor,
        motion_bounce: hyprnux_desktop_sync::motion_bounce(request.get("motionBounce")),
        glass_capable,
        x11,
    });
    let text = serde_json::to_string(&serde_json::json!({ "ops": ops }))
        .expect("Op is always representable as JSON");

    if let Err(err) = writeln!(io::stdout(), "{text}") {
        eprintln!("hyprnux-desktop-sync: failed to write stdout: {err}");
        return fail();
    }

    ExitCode::SUCCESS
}

fn fail() -> ExitCode {
    ExitCode::from(2)
}

/// Exit 3: a settings file that is there cannot be used (`--config`,
/// `--apply-system`). The caller keeps what it had rather than fall back
/// on the defaults.
const UNUSABLE_SETTINGS: u8 = 3;

/// Names each settings file that cannot be used on stderr and returns
/// [`UNUSABLE_SETTINGS`], or `None` when there is none.
fn refuse_unusable(errors: &[String]) -> Option<ExitCode> {
    if errors.is_empty() {
        return None;
    }
    for error in errors {
        eprintln!("hyprnux-desktop-sync: {error}");
    }
    Some(ExitCode::from(UNUSABLE_SETTINGS))
}

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    fail()
}

/// The options after `--config`/`--apply-system`: `--root <dir>` (an
/// absolute folder, default `/`) and, when `dry_run_allowed`, `--dry-run`.
/// `None`: something else, or an option given twice.
fn command_options(args: &[OsString], dry_run_allowed: bool) -> Option<(PathBuf, bool)> {
    let mut root: Option<PathBuf> = None;
    let mut dry_run = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--root" && root.is_none() {
            let dir = PathBuf::from(args.next()?);
            if !dir.is_absolute() {
                return None;
            }
            root = Some(dir);
        } else if arg == "--dry-run" && dry_run_allowed && !dry_run {
            dry_run = true;
        } else {
            return None;
        }
    }
    Some((root.unwrap_or_else(|| PathBuf::from("/")), dry_run))
}

/// `--config`: the resolved settings and the files to watch, as one JSON
/// line. It only reads: the one-time move is not run here (see
/// `hyprnux_desktop_sync::move_shell_desktop_sync`). A file that is there
/// but cannot be used fails it with exit 3, named on stderr, and nothing
/// goes to stdout: never the defaults in its place.
fn config_command(root: &Path) -> ExitCode {
    let paths = hyprnux_desktop_sync::ConfigPaths::from_env(root);
    let loaded = hyprnux_desktop_sync::load_config(&paths);
    if let Some(code) = refuse_unusable(&loaded.errors) {
        return code;
    }
    let text = serde_json::json!({
        "desktopSync": loaded.config,
        "files": paths
            .files()
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>(),
    });
    if let Err(err) = writeln!(io::stdout(), "{text}") {
        eprintln!("hyprnux-desktop-sync: failed to write stdout: {err}");
        return fail();
    }
    ExitCode::SUCCESS
}

/// `--apply-system`: refuses unless root (or `dry_run`), reads the request
/// on stdin, plans from the `/etc` switches, writes, runs `dconf update`
/// when the plan says so (only with the real `/`), and prints the plan.
/// Exit 1: not root, or a file or `dconf update` failed; exit 2: a bad
/// request; exit 3: an `/etc` settings file that is there cannot be used,
/// so nothing is planned or written (`dry_run` too).
fn apply_system_command(root: &Path, dry_run: bool) -> ExitCode {
    use hyprnux_desktop_sync::system_apply::{
        apply_system_plan, effective_uid, plan_system_apply, SystemTarget,
    };

    if !dry_run && effective_uid() != Some(0) {
        eprintln!(
            "hyprnux-desktop-sync: --apply-system writes /etc for every account and must run as root; it never asks for a password itself. Run it as root, or add --dry-run to print the plan."
        );
        return ExitCode::from(1);
    }

    let mut input = String::new();
    if let Err(err) = io::stdin().read_to_string(&mut input) {
        eprintln!("hyprnux-desktop-sync: failed to read stdin: {err}");
        return fail();
    }
    let request: serde_json::Value = match serde_json::from_str(&input) {
        Ok(value) => value,
        Err(err) => {
            eprintln!("hyprnux-desktop-sync: invalid JSON on stdin: {err}");
            return fail();
        }
    };
    let Some(request) = request.as_object() else {
        eprintln!("hyprnux-desktop-sync: expected a JSON object on stdin");
        return fail();
    };
    let ops = match request_ops(request) {
        Ok(ops) => ops,
        Err(message) => {
            eprintln!("hyprnux-desktop-sync: {message}");
            return fail();
        }
    };

    let paths = hyprnux_desktop_sync::ConfigPaths::under(root, None, None);
    let switches = hyprnux_desktop_sync::system_switches(&paths);
    if let Some(code) = refuse_unusable(&switches.errors) {
        return code;
    }
    // The folders on the way must be root's under the real `/`; under
    // `--root`, the root folder's own owner's (root's for an image being
    // built, the caller's own for a test folder).
    let owner_uid = if root == Path::new("/") {
        0
    } else {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(root).map_or(0, |meta| meta.uid())
    };
    let target = SystemTarget {
        root: root.to_path_buf(),
        owner_uid,
    };
    let plan = plan_system_apply(&ops, &switches, &target);

    let mut failed = false;
    let mut dconf_ran = false;
    if !dry_run {
        for error in apply_system_plan(&plan, &target) {
            eprintln!("hyprnux-desktop-sync: {error}");
            failed = true;
        }
        if plan.dconf_update {
            if root == Path::new("/") {
                match std::process::Command::new("dconf").arg("update").status() {
                    Ok(status) if status.success() => dconf_ran = true,
                    Ok(status) => {
                        eprintln!("hyprnux-desktop-sync: dconf update failed: {status}");
                        failed = true;
                    }
                    Err(err) => {
                        eprintln!("hyprnux-desktop-sync: dconf update could not run: {err}");
                        failed = true;
                    }
                }
            } else {
                eprintln!(
                    "hyprnux-desktop-sync: dconf update not run under --root; run it inside that system"
                );
            }
        }
    }
    if plan.profile_warning {
        eprintln!(
            "hyprnux-desktop-sync: /etc/dconf/profile/user does not read the local database: add system-db:local to it, or the dconf settings will not apply"
        );
    }

    let text = serde_json::json!({
        "dryRun": dry_run,
        "root": root.to_string_lossy(),
        "plan": plan,
        "dconfUpdated": dconf_ran,
    });
    if let Err(err) = writeln!(io::stdout(), "{text}") {
        eprintln!("hyprnux-desktop-sync: failed to write stdout: {err}");
        return fail();
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

/// The generator's ops for `request`, read exactly as the generator mode
/// reads it (the same keys, defaults and errors).
fn request_ops(
    request: &serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<hyprnux_desktop_sync::Op>, &'static str> {
    let dark = match request.get("dark") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Bool(dark)) => Some(*dark),
        Some(_) => return Err("\"dark\" must be true, false, or null"),
    };
    let appearance = request
        .get("appearance")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let palette: Option<Palette> = match request.get("palette") {
        None => load_palette(),
        Some(serde_json::Value::Null) => None,
        Some(value) => parse_palette_value(value),
    };
    let glass_capable = match request.get("glass") {
        None => true,
        Some(serde_json::Value::Bool(glass)) => *glass,
        Some(_) => return Err("\"glass\" must be true or false"),
    };
    let zen_profiles: Vec<String> = match request.get("zenProfiles") {
        None => discover_zen_profiles(),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(_) => Vec::new(),
    };
    let hyprland_cursor = request
        .get("hyprlandCursor")
        .and_then(serde_json::Value::as_bool)
        == Some(true);
    let x11 = x11_scale(request)?;
    Ok(generate_from(&Inputs {
        appearance: &appearance,
        dark,
        palette: palette.as_ref(),
        zen_profiles: &zen_profiles,
        hyprland_cursor,
        motion_bounce: hyprnux_desktop_sync::motion_bounce(request.get("motionBounce")),
        glass_capable,
        x11,
    }))
}

/// Stdin's `x11Scale`, `screenScales` and `xwaylandZeroScaling` as
/// [`Inputs::x11`]. `x11Scale` absent or `null`: the scale is off, `None`.
/// `screenScales` absent: no screen known; `xwaylandZeroScaling` absent:
/// `true`, the Hyprnux default. Every key is checked whether or not the
/// scale is on, and a wrong type is an error (exit 2), like `glass`.
fn x11_scale(
    request: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<X11Scale>, &'static str> {
    use serde_json::Value;

    let screen_scales = match request.get("screenScales") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(Value::as_f64)
            .collect::<Option<Vec<f64>>>()
            .ok_or("\"screenScales\" must be an array of numbers")?,
        Some(_) => return Err("\"screenScales\" must be an array of numbers"),
    };

    let zero_scaling = match request.get("xwaylandZeroScaling") {
        None => true,
        Some(Value::Bool(zero)) => *zero,
        Some(_) => return Err("\"xwaylandZeroScaling\" must be true or false"),
    };

    const BAD_SCALE: &str = "\"x11Scale\" must be null, {\"mode\": \"auto\"} or {\"mode\": \"fixed\", \"value\": <number>}";
    let mode = match request.get("x11Scale") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(scale)) => match scale.get("mode").and_then(Value::as_str) {
            Some("auto") => X11ScaleMode::Auto,
            Some("fixed") => X11ScaleMode::Fixed(
                scale
                    .get("value")
                    .and_then(Value::as_f64)
                    .ok_or(BAD_SCALE)?,
            ),
            _ => return Err(BAD_SCALE),
        },
        Some(_) => return Err(BAD_SCALE),
    };

    Ok(Some(X11Scale {
        mode,
        screen_scales,
        zero_scaling,
    }))
}

/// Reads `$HOME/.zen/profiles.ini` and parses it with
/// [`parse_zen_profiles_ini`] — the one piece of real I/O behind the
/// `zenProfiles` default (see this binary's own doc). `$HOME` unset, the
/// file missing, or unreadable: no profiles, never an error (Zen simply
/// isn't installed, or has never run).
fn discover_zen_profiles() -> Vec<String> {
    let Some(home) = std::env::var_os("HOME").and_then(|h| h.into_string().ok()) else {
        return Vec::new();
    };
    let profiles_ini = std::path::Path::new(&home)
        .join(".zen")
        .join("profiles.ini");
    match std::fs::read_to_string(&profiles_ini) {
        Ok(text) => parse_zen_profiles_ini(&text, &home),
        Err(_) => Vec::new(),
    }
}
