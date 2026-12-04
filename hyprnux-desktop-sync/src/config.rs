//! The desktop sync's own settings file, `desktop-sync.json`, read
//! in layers, and the one-time move of the shell's `desktopSync` keys into
//! it. Modelled on the pet's `pets.json` (see
//! `hyprnux-pet-core::config`): the same layers, the same file format, the
//! same move with a marker.
//!
//! ```text
//! 1  the built-in defaults        defaults()                                  no file
//! 2  the shell's system config    /etc/hyprnux-shell/config.json             its `desktopSync` key, read only
//! 3  the system settings file     /etc/hyprnux/desktop-sync.json             LayerKind::Own
//! 4  the shell's user config      <config>/hyprnux-shell/config.json         its `desktopSync` key, read only
//! 5  the user settings file       <config>/hyprnux/desktop-sync.json         LayerKind::Own
//! ```
//!
//! The move is not active yet: [`load`] never runs it, so layer 4 is always
//! read, marker or not, and no command writes a user file. The Settings page
//! still writes the shell's `desktopSync` key; [`move_shell_desktop_sync`]
//! is to be called once that page writes `desktop-sync.json` instead.
//!
//! A later layer beats the ones before it, leaf by leaf: objects merge key
//! by key, anything else replaces. A file that is missing adds nothing, nor
//! does a shell config without a `desktopSync` object. A file that is there
//! but cannot be read, is too large, is empty, is not JSON or not what its
//! kind asks for is an error, in [`Resolved::errors`]: the commands fail on
//! it rather than fall back on the defaults, so a file caught mid-write or
//! with a typo never turns on what its owner turned off. A wrong value
//! inside `desktopSync` is not an error: that key alone is its default.
//!
//! Every path is given by the caller ([`ConfigPaths`]), so tests and the
//! Settings app can point the layers anywhere. Nothing here prints: the
//! binary puts the errors on stderr.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// The key the settings sit under, in the shell's config and in
/// `desktop-sync.json` alike.
pub const CONFIG_KEY: &str = "desktopSync";

/// The shell's system config: its `desktopSync` key is layer 2, read only.
pub const SHELL_SYSTEM_CONFIG: &str = "/etc/hyprnux-shell/config.json";

/// The system settings file, layer 3.
pub const SYSTEM_CONFIG: &str = "/etc/hyprnux/desktop-sync.json";

/// The shell's user config, under the config folder (`$XDG_CONFIG_HOME`):
/// its `desktopSync` key is layer 4.
pub const SHELL_USER_CONFIG: &str = "hyprnux-shell/config.json";

/// The user settings file, under the config folder: layer 5.
pub const USER_CONFIG: &str = "hyprnux/desktop-sync.json";

/// The marker of the one-time move, under the state folder
/// (`$XDG_STATE_HOME`). Named like the pet's
/// `hyprnux/pets/shell-pets-moved`. Only [`move_shell_desktop_sync`] makes
/// it, and no command calls that yet; [`load`] never looks at it.
pub const MOVE_MARKER: &str = "hyprnux/desktop-sync/shell-desktop-sync-moved";

/// The most a `desktop-sync.json` may hold (the bound of `pets.json`).
pub const OWN_MAX_BYTES: u64 = 64 * 1024;

/// The most a shell config file may hold to be read.
pub const SHELL_MAX_BYTES: u64 = 1024 * 1024;

/// The targets with a switch under `targets`, in the order of the shell's
/// `default.json`. `xwayland` has none: `x11Scale` decides it.
pub const SWITCHABLE_TARGETS: &[&str] = &[
    "fonts", "theme", "hyprland", "icons", "cursor", "shape", "colors", "zen", "terminal", "code",
];

/// The modes `x11Scale` may take.
const X11_SCALE_MODES: &[&str] = &["auto", "fixed", "off"];

/// The built-in defaults, layer 1: the values the shell's `default.json`
/// held under `desktopSync`.
pub fn defaults() -> Value {
    json!({
        "enabled": true,
        "targets": {
            "fonts": true,
            "theme": true,
            "hyprland": true,
            "icons": true,
            "cursor": true,
            "shape": true,
            "colors": true,
            "zen": false,
            "terminal": false,
            "code": true
        },
        "x11Scale": "auto",
        "x11ScaleValue": 1.0
    })
}

/// `absolute` (an `/etc` path) under `root`: itself when `root` is `/`.
pub fn rooted(root: &Path, absolute: &str) -> PathBuf {
    root.join(absolute.trim_start_matches('/'))
}

/// Where the layers and the marker are. A user path is `None` when there is
/// no config or state folder: that layer is not read, and nothing is moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPaths {
    /// Layer 2: the shell's system config.
    pub shell_system: PathBuf,
    /// Layer 3: the system settings file.
    pub own_system: PathBuf,
    /// Layer 4: the shell's user config.
    pub shell_user: Option<PathBuf>,
    /// Layer 5: the user settings file.
    pub own_user: Option<PathBuf>,
    /// The marker of the one-time move.
    pub move_marker: Option<PathBuf>,
}

impl ConfigPaths {
    /// The paths with the `/etc` files under `root` (`/` in production), the
    /// user files under `config_home` and the marker under `state_home`.
    pub fn under(root: &Path, config_home: Option<&Path>, state_home: Option<&Path>) -> Self {
        Self {
            shell_system: rooted(root, SHELL_SYSTEM_CONFIG),
            own_system: rooted(root, SYSTEM_CONFIG),
            shell_user: config_home.map(|config| config.join(SHELL_USER_CONFIG)),
            own_user: config_home.map(|config| config.join(USER_CONFIG)),
            move_marker: state_home.map(|state| state.join(MOVE_MARKER)),
        }
    }

    /// The paths for this process: the `/etc` files under `root`, the
    /// config and state folders from the environment (the shared XDG rule
    /// of `hyprnux_appearance::xdg`: a variable counts only when absolute).
    pub fn from_env(root: &Path) -> Self {
        use hyprnux_appearance::xdg;
        Self::under(
            root,
            xdg::config_home().as_deref(),
            xdg::state_home().as_deref(),
        )
    }

    /// The four layer files, the lowest first: what a reader watches. The
    /// shell's user config is always in the list: the Settings page writes
    /// its `desktopSync` key, and a reader must see that change.
    pub fn files(&self) -> Vec<&Path> {
        [
            Some(self.shell_system.as_path()),
            Some(self.own_system.as_path()),
            self.shell_user.as_deref(),
            self.own_user.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// What of a layer's file counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    /// A shell config file: only its `desktopSync` object counts; any other
    /// value there counts as none. Bound: [`SHELL_MAX_BYTES`].
    Shell,
    /// A `desktop-sync.json`: `{"desktopSync": {...}}`. Only `desktopSync`
    /// counts; a `desktopSync` that is not an object, or a `version` other
    /// than 1 (absent means 1), makes it a broken file. Bound:
    /// [`OWN_MAX_BYTES`].
    Own,
}

/// The layers to read, the lowest first, without the built-in defaults.
/// `moved`: the shell's user `desktopSync` keys were moved to the user
/// file, so the shell's user config is no longer read. [`load`] always
/// passes `false` while the move is not active.
pub fn layers(paths: &ConfigPaths, moved: bool) -> Vec<(PathBuf, LayerKind)> {
    let shell_user = if moved {
        None
    } else {
        paths.shell_user.as_deref()
    };
    [
        (Some(paths.shell_system.as_path()), LayerKind::Shell),
        (Some(paths.own_system.as_path()), LayerKind::Own),
        (shell_user, LayerKind::Shell),
        (paths.own_user.as_deref(), LayerKind::Own),
    ]
    .into_iter()
    .filter_map(|(path, kind)| Some((path?.to_path_buf(), kind)))
    .collect()
}

/// The system layers only (2 and 3): what `--apply-system` reads. Never a
/// user file.
pub fn system_layers(paths: &ConfigPaths) -> Vec<(PathBuf, LayerKind)> {
    vec![
        (paths.shell_system.clone(), LayerKind::Shell),
        (paths.own_system.clone(), LayerKind::Own),
    ]
}

/// The settings the layers give, and what went wrong reading them.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// The `desktopSync` object: the defaults, each layer over them, every
    /// known key checked ([`check`]). Unknown keys are kept as they are.
    /// Not to be used when `errors` is not empty.
    pub config: Value,
    /// One line per layer that is there but cannot be used (see the module
    /// doc): the commands fail when there is one.
    pub errors: Vec<String>,
}

/// The defaults with `layers` over them, the lowest first.
pub fn resolve(layers: &[(PathBuf, LayerKind)]) -> Resolved {
    let mut merged = match defaults() {
        Value::Object(map) => map,
        _ => unreachable!("the defaults are an object"),
    };
    let mut errors = Vec::new();
    for (path, kind) in layers {
        match read_layer(path, *kind) {
            Ok(Some(layer)) => deep_merge(&mut merged, &layer),
            Ok(None) => {}
            Err(reason) => errors.push(format!("{} cannot be used: {reason}", path.display())),
        }
    }
    Resolved {
        config: Value::Object(check(merged)),
        errors,
    }
}

/// `over` merged into `base`, leaf by leaf: objects key by key, anything
/// else (a scalar, an array, `null`) replaces.
pub fn deep_merge(base: &mut Map<String, Value>, over: &Map<String, Value>) {
    for (key, value) in over {
        match (base.get_mut(key), value) {
            (Some(Value::Object(below)), Value::Object(above)) => deep_merge(below, above),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Every known key of `merged` checked: a value of the wrong type is the
/// default, `x11Scale` must be one of its modes, `x11ScaleValue` is held
/// to `1.0..=3.0` (the Settings slider's range, as the shell does).
fn check(mut merged: Map<String, Value>) -> Map<String, Value> {
    let defaults = defaults();
    if !merged.get("enabled").is_some_and(Value::is_boolean) {
        merged.insert("enabled".into(), defaults["enabled"].clone());
    }
    let mut targets = match merged.remove("targets") {
        Some(Value::Object(targets)) => targets,
        _ => Map::new(),
    };
    for target in SWITCHABLE_TARGETS {
        if !targets.get(*target).is_some_and(Value::is_boolean) {
            targets.insert((*target).into(), defaults["targets"][*target].clone());
        }
    }
    merged.insert("targets".into(), Value::Object(targets));
    let mode_known = merged
        .get("x11Scale")
        .and_then(Value::as_str)
        .is_some_and(|mode| X11_SCALE_MODES.contains(&mode));
    if !mode_known {
        merged.insert("x11Scale".into(), defaults["x11Scale"].clone());
    }
    let value = match merged.get("x11ScaleValue").and_then(Value::as_f64) {
        Some(value) if value.is_finite() => value.clamp(1.0, 3.0),
        _ => 1.0,
    };
    merged.insert("x11ScaleValue".into(), json!(value));
    merged
}

/// What a layer's file adds: `None` when it is missing (or, for a shell
/// config, has no `desktopSync` object), or why it cannot be used.
fn read_layer(path: &Path, kind: LayerKind) -> Result<Option<Map<String, Value>>, String> {
    let max = match kind {
        LayerKind::Shell => SHELL_MAX_BYTES,
        LayerKind::Own => OWN_MAX_BYTES,
    };
    let text = match read_bounded(path, max) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if text.trim().is_empty() {
        return Err("the file is empty".into());
    }
    let content = match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(content)) => content,
        Ok(_) => return Err("the file is not a JSON object".into()),
        Err(error) => return Err(format!("invalid JSON: {error}")),
    };
    match kind {
        LayerKind::Shell => Ok(match content.get(CONFIG_KEY) {
            Some(Value::Object(keys)) => Some(keys.clone()),
            _ => None,
        }),
        LayerKind::Own => own_keys(&content).map(Some),
    }
}

/// The `desktopSync` object of a `desktop-sync.json`'s content (empty when
/// it has none), or why the file is broken.
fn own_keys(content: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    if content
        .get("version")
        .is_some_and(|version| version.as_f64() != Some(1.0))
    {
        return Err("its version is not one this program reads".into());
    }
    match content.get(CONFIG_KEY) {
        None => Ok(Map::new()),
        Some(Value::Object(keys)) => Ok(keys.clone()),
        Some(_) => Err(format!("{CONFIG_KEY} is not a JSON object")),
    }
}

/// What `path` holds, as text (what is not UTF-8 is replaced). Only a
/// regular file is read (a link to one is followed), and one past `max`
/// bytes is an error. A missing file is [`io::ErrorKind::NotFound`].
pub fn read_bounded(path: &Path, max: u64) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the file is too large",
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// What the one-time move came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveOutcome {
    /// The shell's `desktopSync` keys were merged under the user file's,
    /// and the marker made.
    Moved,
    /// The shell's user config has no `desktopSync` keys (or is missing):
    /// only the marker was made.
    NothingToMove,
    /// The marker was there: nothing was done.
    AlreadyDone,
    /// The move was not made, for this reason: nothing was written, and it
    /// is tried again at the next run.
    Kept(String),
}

impl MoveOutcome {
    /// Whether the shell's user `desktopSync` keys are no longer to be
    /// read: they are in the user file, or were never there.
    pub fn is_done(&self) -> bool {
        !matches!(self, Self::Kept(_))
    }
}

/// Moves the `desktopSync` keys of the shell's user config `shell_user`
/// into the user settings file `own_user`, then makes `marker`, unless the
/// marker is there. The keys the user file already has win; values and
/// unknown keys are copied as they are. The shell's file is only read.
/// Every write is whole (a temporary file in the same folder, then a
/// rename). Two runs at once end with the same file: a run that sees the
/// user file change under it reads it again before writing.
///
/// Not active yet: no command of the binary and not [`load`] call it, so
/// nothing writes the marker or `desktop-sync.json`. It is to be called
/// (before [`load`], passing [`MoveOutcome::is_done`] on to [`layers`])
/// once the Settings page writes `desktop-sync.json` instead of the
/// shell's `desktopSync` key; until then a move would hide what that page
/// writes.
pub fn move_shell_desktop_sync(shell_user: &Path, own_user: &Path, marker: &Path) -> MoveOutcome {
    if marker.exists() {
        return MoveOutcome::AlreadyDone;
    }
    let keys = match shell_keys(shell_user) {
        Ok(keys) => keys,
        Err(reason) => return MoveOutcome::Kept(reason),
    };
    let moved = match keys {
        Some(keys) => match merge_under(own_user, &keys) {
            Ok(()) => MoveOutcome::Moved,
            Err(reason) => return MoveOutcome::Kept(reason),
        },
        None => MoveOutcome::NothingToMove,
    };
    match hyprnux_appearance::fs::write_atomic(marker, b"") {
        Ok(()) => moved,
        Err(error) => MoveOutcome::Kept(format!("{}: {error}", marker.display())),
    }
}

/// The `desktopSync` object of the shell's user config: none when there is
/// no file, no such key, or an empty or non-object one, or why the file
/// cannot be told.
fn shell_keys(shell_user: &Path) -> Result<Option<Map<String, Value>>, String> {
    let text = match read_bounded(shell_user, SHELL_MAX_BYTES) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", shell_user.display())),
    };
    if text.trim().is_empty() {
        return Err(format!(
            "{} is empty (another writer mid-write?)",
            shell_user.display()
        ));
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(mut content)) => Ok(match content.remove(CONFIG_KEY) {
            Some(Value::Object(keys)) if !keys.is_empty() => Some(keys),
            _ => None,
        }),
        Ok(_) => Err(format!("{} is not a JSON object", shell_user.display())),
        Err(error) => Err(format!("{}: {error}", shell_user.display())),
    }
}

/// `below` merged under the `desktopSync` object of the user file `own`
/// (made when missing), the file's own keys winning. Tried twice when the
/// file changes between the read and the write.
fn merge_under(own: &Path, below: &Map<String, Value>) -> Result<(), String> {
    let at = |reason: String| format!("{}: {reason}", own.display());
    for _ in 0..2 {
        let before = read_own_text(own).map_err(at)?;
        let mut content = match before.as_deref().filter(|text| !text.trim().is_empty()) {
            None => Map::new(),
            Some(text) => match serde_json::from_str::<Value>(text) {
                Ok(Value::Object(content)) => content,
                Ok(_) => return Err(at("the file is not a JSON object".into())),
                Err(error) => return Err(at(format!("invalid JSON: {error}"))),
            },
        };
        let mut merged = below.clone();
        deep_merge(&mut merged, &own_keys(&content).map_err(at)?);
        let merged = Value::Object(merged);
        let unchanged = content.get(CONFIG_KEY) == Some(&merged);
        content.insert(CONFIG_KEY.into(), merged);
        let mut text = serde_json::to_string_pretty(&content).map_err(|e| at(e.to_string()))?;
        text.push('\n');
        if text.len() as u64 > OWN_MAX_BYTES {
            return Err(at("the file would be too large".into()));
        }
        if read_own_text(own).map_err(at)? != before {
            continue;
        }
        if !unchanged {
            hyprnux_appearance::fs::write_atomic(own, text.as_bytes())
                .map_err(|e| at(e.to_string()))?;
        }
        return Ok(());
    }
    Err(at("the file kept changing while it was being merged".into()))
}

/// The user file's text: none when it is missing.
fn read_own_text(own: &Path) -> Result<Option<String>, String> {
    match read_bounded(own, OWN_MAX_BYTES) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// What [`load`] gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    /// The resolved `desktopSync` object. Not to be used when `errors` is
    /// not empty.
    pub config: Value,
    /// One line per layer that is there but cannot be used.
    pub errors: Vec<String>,
}

/// The settings for this account: the five layers, the shell's user
/// `desktopSync` keys always among them (under the user file), whatever
/// the marker. Only reads: no move, no marker, no file written (see
/// [`move_shell_desktop_sync`] for when the move is to be turned on).
pub fn load(paths: &ConfigPaths) -> Loaded {
    let resolved = resolve(&layers(paths, false));
    Loaded {
        config: resolved.config,
        errors: resolved.errors,
    }
}

/// The switches the system tier applies with: never a user file.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemSwitches {
    /// `enabled` from the two `/etc` layers alone, never the built-in
    /// default: absent there, desktop sync is off for every account (the
    /// rule of Settings' `SYSTEM_OWN_ONLY`), so a package default never
    /// turns it on machine-wide without an administrator.
    pub enabled: bool,
    /// `targets`: the built-in defaults with the two `/etc` layers over
    /// them.
    pub targets: Map<String, Value>,
    /// One line per `/etc` layer that is there but cannot be used: nothing
    /// is to be applied when there is one.
    pub errors: Vec<String>,
}

/// The system tier's switches from the `/etc` layers of `paths`.
pub fn system_switches(paths: &ConfigPaths) -> SystemSwitches {
    let layers = system_layers(paths);
    let mut own = Map::new();
    for (path, kind) in &layers {
        if let Ok(Some(layer)) = read_layer(path, *kind) {
            deep_merge(&mut own, &layer);
        }
    }
    let resolved = resolve(&layers);
    let targets = match &resolved.config["targets"] {
        Value::Object(targets) => targets.clone(),
        _ => Map::new(),
    };
    SystemSwitches {
        enabled: own.get("enabled") == Some(&Value::Bool(true)),
        targets,
        errors: resolved.errors,
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
