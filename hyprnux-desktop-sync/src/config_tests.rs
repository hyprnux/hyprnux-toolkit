//! The layers, the checks of each key, the one-time move and its marker,
//! and the system switches, on files under a scratch folder of each test's
//! own (never the real `/etc`, `~/.config` or `~/.local/state`).

use std::fs;
use std::path::{Path, PathBuf};

use hyprnux_appearance::testing::ScratchDir;
use serde_json::{json, Value};

use super::*;

/// A scratch machine: `root/etc`, and a home with `.config` and
/// `.local/state`.
struct Machine {
    dir: ScratchDir,
}

impl Machine {
    fn new() -> Self {
        Self {
            dir: ScratchDir::new("desktop-sync-config"),
        }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("root")
    }

    fn config_home(&self) -> PathBuf {
        self.dir.path().join("home/.config")
    }

    fn state_home(&self) -> PathBuf {
        self.dir.path().join("home/.local/state")
    }

    fn paths(&self) -> ConfigPaths {
        ConfigPaths::under(
            &self.root(),
            Some(&self.config_home()),
            Some(&self.state_home()),
        )
    }

    fn put(&self, path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn shell_system(&self, text: &str) {
        self.put(&self.paths().shell_system, text);
    }

    fn own_system(&self, text: &str) {
        self.put(&self.paths().own_system, text);
    }

    fn shell_user(&self, text: &str) {
        self.put(&self.paths().shell_user.unwrap(), text);
    }

    fn own_user(&self, text: &str) {
        self.put(&self.paths().own_user.unwrap(), text);
    }

    fn own_user_on_disk(&self) -> Option<Value> {
        let text = fs::read_to_string(self.paths().own_user.unwrap()).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }

    fn marked(&self) -> bool {
        self.paths().move_marker.unwrap().exists()
    }

    fn move_now(&self) -> MoveOutcome {
        let paths = self.paths();
        move_shell_desktop_sync(
            paths.shell_user.as_deref().unwrap(),
            paths.own_user.as_deref().unwrap(),
            paths.move_marker.as_deref().unwrap(),
        )
    }

    /// The five layers, nothing moved.
    fn resolved(&self) -> Resolved {
        resolve(&layers(&self.paths(), false))
    }
}

fn with(changes: Value) -> Value {
    let mut config = match defaults() {
        Value::Object(map) => map,
        _ => unreachable!(),
    };
    if let Value::Object(changes) = changes {
        deep_merge(&mut config, &changes);
    }
    Value::Object(config)
}

// -- Paths --

#[test]
fn paths_sit_under_the_root_and_the_xdg_folders() {
    let paths = ConfigPaths::under(
        Path::new("/r"),
        Some(Path::new("/c")),
        Some(Path::new("/s")),
    );
    assert_eq!(
        paths,
        ConfigPaths {
            shell_system: "/r/etc/hyprnux-shell/config.json".into(),
            own_system: "/r/etc/hyprnux/desktop-sync.json".into(),
            shell_user: Some("/c/hyprnux-shell/config.json".into()),
            own_user: Some("/c/hyprnux/desktop-sync.json".into()),
            move_marker: Some("/s/hyprnux/desktop-sync/shell-desktop-sync-moved".into()),
        }
    );
    assert_eq!(
        paths.files(),
        [
            Path::new("/r/etc/hyprnux-shell/config.json"),
            Path::new("/r/etc/hyprnux/desktop-sync.json"),
            Path::new("/c/hyprnux-shell/config.json"),
            Path::new("/c/hyprnux/desktop-sync.json"),
        ]
    );
    let real = ConfigPaths::under(Path::new("/"), None, None);
    assert_eq!(real.shell_system, Path::new(SHELL_SYSTEM_CONFIG));
    assert_eq!(real.own_system, Path::new(SYSTEM_CONFIG));
    assert_eq!(real.files().len(), 2, "no config folder: no user file");
}

#[test]
fn the_shell_user_layer_is_dropped_once_moved() {
    let paths = ConfigPaths::under(Path::new("/r"), Some(Path::new("/c")), None);
    let kinds = |moved| {
        layers(&paths, moved)
            .into_iter()
            .map(|(path, kind)| (path.display().to_string(), kind))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(false),
        [
            ("/r/etc/hyprnux-shell/config.json".into(), LayerKind::Shell),
            ("/r/etc/hyprnux/desktop-sync.json".into(), LayerKind::Own),
            ("/c/hyprnux-shell/config.json".into(), LayerKind::Shell),
            ("/c/hyprnux/desktop-sync.json".into(), LayerKind::Own),
        ]
    );
    assert_eq!(
        kinds(true),
        [
            ("/r/etc/hyprnux-shell/config.json".into(), LayerKind::Shell),
            ("/r/etc/hyprnux/desktop-sync.json".into(), LayerKind::Own),
            ("/c/hyprnux/desktop-sync.json".into(), LayerKind::Own),
        ]
    );
}

// -- Layers --

#[test]
fn no_file_at_all_gives_the_shell_defaults() {
    let machine = Machine::new();
    let resolved = machine.resolved();
    assert_eq!(resolved.config, defaults());
    assert!(resolved.errors.is_empty());
    assert_eq!(defaults()["targets"].as_object().unwrap().len(), 10);
    assert_eq!(defaults()["x11Scale"], "auto");
    assert_eq!(defaults()["x11ScaleValue"], 1.0);
}

#[test]
fn each_layer_beats_the_one_below_it() {
    let machine = Machine::new();
    machine.shell_system(r#"{"desktopSync":{"x11Scale":"off","targets":{"zen":true}}}"#);
    assert_eq!(
        machine.resolved().config,
        with(json!({"x11Scale": "off", "targets": {"zen": true}}))
    );

    machine.own_system(r#"{"desktopSync":{"x11Scale":"fixed"}}"#);
    assert_eq!(
        machine.resolved().config,
        with(json!({"x11Scale": "fixed", "targets": {"zen": true}}))
    );

    machine.shell_user(r#"{"desktopSync":{"x11ScaleValue":2,"targets":{"zen":false}}}"#);
    assert_eq!(
        machine.resolved().config,
        with(json!({"x11Scale": "fixed", "x11ScaleValue": 2.0, "targets": {"zen": false}}))
    );

    machine.own_user(r#"{"desktopSync":{"x11ScaleValue":1.5,"enabled":false}}"#);
    assert_eq!(
        machine.resolved().config,
        with(json!({
            "enabled": false,
            "x11Scale": "fixed",
            "x11ScaleValue": 1.5,
            "targets": {"zen": false},
        }))
    );
}

#[test]
fn a_partial_file_keeps_every_other_key() {
    let machine = Machine::new();
    machine.own_user(r#"{"desktopSync":{"targets":{"icons":false}}}"#);
    let config = machine.resolved().config;
    assert_eq!(config["targets"]["icons"], false);
    assert_eq!(
        config["targets"]["fonts"], true,
        "the rest of targets stays"
    );
    assert_eq!(config["enabled"], true);
    assert_eq!(config["x11Scale"], "auto");
}

#[test]
fn the_shell_files_count_only_through_their_desktop_sync_key() {
    let machine = Machine::new();
    machine.shell_system(r#"{"enabled":false,"pets":{"enabled":true},"desktopSync":3}"#);
    machine.shell_user(r#"{"i18n":{"language":"fr"}}"#);
    let resolved = machine.resolved();
    assert_eq!(resolved.config, defaults());
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
}

#[test]
fn the_own_file_counts_only_through_its_desktop_sync_key() {
    let machine = Machine::new();
    machine.own_user(r#"{"enabled":false,"version":1,"desktopSync":{"enabled":false}}"#);
    let resolved = machine.resolved();
    assert_eq!(resolved.config, with(json!({"enabled": false})));
    assert!(resolved.errors.is_empty());

    machine.own_user(r#"{"enabled":false}"#);
    assert_eq!(machine.resolved().config, defaults());
}

#[test]
fn a_broken_file_that_is_there_is_an_error_naming_it() {
    let machine = Machine::new();
    machine.own_system(r#"{"desktopSync":{"x11Scale":"off"}}"#);
    for (broken, reason) in [
        ("{not json", "invalid JSON"),
        ("[1, 2]", "not a JSON object"),
        ("", "empty"),
        ("   \n", "empty"),
        (r#"{"desktopSync":[]}"#, "desktopSync"),
        (
            r#"{"version":2,"desktopSync":{"enabled":false}}"#,
            "version",
        ),
    ] {
        machine.own_user(broken);
        let errors = machine.resolved().errors;
        assert_eq!(errors.len(), 1, "{broken:?}");
        assert!(
            errors[0].contains("desktop-sync.json cannot be used") && errors[0].contains(reason),
            "{broken:?}: {errors:?}"
        );
    }

    machine.shell_system("{oops");
    let errors = machine.resolved().errors;
    assert_eq!(errors.len(), 2);
    assert!(errors[0].contains("hyprnux-shell/config.json cannot be used"));
}

#[test]
fn a_missing_file_or_a_shell_config_without_the_key_is_no_error() {
    let machine = Machine::new();
    assert!(machine.resolved().errors.is_empty());
    machine.shell_user(r#"{"bar":{"height":30}}"#);
    machine.shell_system(r#"{"desktopSync":"not an object"}"#);
    let resolved = machine.resolved();
    assert!(resolved.errors.is_empty(), "{:?}", resolved.errors);
    assert_eq!(resolved.config, defaults());
}

#[test]
fn a_file_past_its_bound_is_an_error() {
    let machine = Machine::new();
    let padding = " ".repeat(OWN_MAX_BYTES as usize);
    machine.own_user(&format!(
        r#"{{"desktopSync":{{"enabled":false}}}}{padding}"#
    ));
    let errors = machine.resolved().errors;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("too large"));
}

#[test]
fn a_folder_where_the_file_goes_is_an_error() {
    let machine = Machine::new();
    fs::create_dir_all(machine.paths().own_user.unwrap()).unwrap();
    let errors = machine.resolved().errors;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("not a regular file"));
}

#[test]
fn a_wrong_value_is_the_default_and_unknown_keys_are_kept() {
    let machine = Machine::new();
    machine.own_system(r#"{"desktopSync":{"enabled":false,"x11ScaleValue":2.5}}"#);
    machine.own_user(
        r#"{"desktopSync":{"enabled":"no","targets":{"fonts":0,"later":true},"x11Scale":"huge","x11ScaleValue":9,"future":{"a":1}}}"#,
    );
    let config = machine.resolved().config;
    assert_eq!(
        config["enabled"], true,
        "a wrong type is the built-in default"
    );
    assert_eq!(config["targets"]["fonts"], true);
    assert_eq!(
        config["targets"]["later"], true,
        "an unknown target is kept"
    );
    assert_eq!(config["x11Scale"], "auto");
    assert_eq!(config["x11ScaleValue"], 3.0, "held to the slider's range");
    assert_eq!(config["future"], json!({"a": 1}));

    machine.own_user(r#"{"desktopSync":{"targets":null,"x11ScaleValue":0.2}}"#);
    let config = machine.resolved().config;
    assert_eq!(config["targets"], defaults()["targets"]);
    assert_eq!(config["x11ScaleValue"], 1.0);
}

/// With the move done: the shell's config no longer has `desktopSync` anywhere,
/// and the desktop sync still has every setting, from its own defaults and
/// files.
#[test]
fn the_settings_need_no_desktop_sync_key_in_the_shell_config() {
    let machine = Machine::new();
    machine.shell_system(r#"{"hyprglass":{"enabled":true},"appearance":{"roundWindows":false}}"#);
    machine.shell_user(r#"{"i18n":{"language":"fr"}}"#);
    let loaded = load(&machine.paths());
    assert_eq!(loaded.config, defaults());
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    assert!(!machine.marked(), "load moves nothing");

    machine.own_user(r#"{"desktopSync":{"targets":{"terminal":true}}}"#);
    let loaded = load(&machine.paths());
    assert_eq!(loaded.config, with(json!({"targets": {"terminal": true}})));
}

// -- The one-time move --

#[test]
fn the_shell_keys_are_moved_as_they_are_and_the_marker_made() {
    let machine = Machine::new();
    let shell = r#"{"i18n":{"language":"fr"},"desktopSync":{"enabled":false,"targets":{"zen":true},"mine":[1,{"a":null}]}}"#;
    machine.shell_user(shell);
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    assert_eq!(
        machine.own_user_on_disk(),
        Some(json!({"desktopSync": {
            "enabled": false,
            "targets": {"zen": true},
            "mine": [1, {"a": null}],
        }})),
        "values and unknown keys travel, nothing of the shell's other keys"
    );
    assert!(machine.marked());
    assert_eq!(
        fs::read_to_string(machine.paths().shell_user.unwrap()).unwrap(),
        shell,
        "the shell's file is never changed"
    );
    let own = fs::read_to_string(machine.paths().own_user.unwrap()).unwrap();
    assert!(own.ends_with("}\n"), "pretty JSON with a final newline");
}

#[test]
fn the_keys_the_own_file_has_win_and_the_rest_come_in_under_them() {
    let machine = Machine::new();
    machine.shell_user(
        r#"{"desktopSync":{"enabled":false,"x11Scale":"off","targets":{"zen":true,"icons":false}}}"#,
    );
    machine.own_user(r#"{"note":"x","desktopSync":{"x11Scale":"fixed","targets":{"icons":true}}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    assert_eq!(
        machine.own_user_on_disk(),
        Some(json!({"note": "x", "desktopSync": {
            "enabled": false,
            "x11Scale": "fixed",
            "targets": {"zen": true, "icons": true},
        }}))
    );
    assert!(machine.marked());
}

#[test]
fn no_desktop_sync_key_makes_only_the_marker() {
    for shell in [
        Some("{}"),
        Some(r#"{"i18n":{}}"#),
        Some(r#"{"desktopSync":{}}"#),
        Some(r#"{"desktopSync":3}"#),
        Some(r#"{"desktopSync":null}"#),
        None,
    ] {
        let machine = Machine::new();
        if let Some(shell) = shell {
            machine.shell_user(shell);
        }
        assert_eq!(machine.move_now(), MoveOutcome::NothingToMove, "{shell:?}");
        assert_eq!(machine.own_user_on_disk(), None, "{shell:?}: no file made");
        assert!(machine.marked(), "{shell:?}");
    }
}

#[test]
fn nothing_to_move_leaves_an_existing_own_file_alone() {
    let machine = Machine::new();
    machine.shell_user("{}");
    machine.own_user(r#"{"desktopSync":{"enabled":false}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::NothingToMove);
    assert_eq!(
        fs::read_to_string(machine.paths().own_user.unwrap()).unwrap(),
        r#"{"desktopSync":{"enabled":false}}"#
    );
}

#[test]
fn the_marker_makes_it_a_no_op_even_after_the_own_file_is_deleted() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    fs::remove_file(machine.paths().own_user.unwrap()).unwrap();
    machine.shell_user(r#"{"desktopSync":{"enabled":false,"x11Scale":"off"}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::AlreadyDone);
    assert_eq!(
        machine.own_user_on_disk(),
        None,
        "deleted means the defaults"
    );
    assert_eq!(
        resolve(&layers(&machine.paths(), true)).config,
        defaults(),
        "once moved, the shell's user keys are not among the layers"
    );
}

#[test]
fn a_second_run_changes_nothing() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    let first = fs::read_to_string(machine.paths().own_user.unwrap()).unwrap();
    assert_eq!(machine.move_now(), MoveOutcome::AlreadyDone);
    // Even with the marker gone, merging the same keys again is the same file.
    fs::remove_file(machine.paths().move_marker.unwrap()).unwrap();
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    assert_eq!(
        fs::read_to_string(machine.paths().own_user.unwrap()).unwrap(),
        first
    );
}

#[test]
fn a_broken_own_file_is_left_as_it_is_with_no_marker() {
    for broken in [
        "{not json",
        "[]",
        r#"{"desktopSync":7}"#,
        r#"{"version":2}"#,
    ] {
        let machine = Machine::new();
        machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
        machine.own_user(broken);
        let outcome = machine.move_now();
        assert!(
            matches!(outcome, MoveOutcome::Kept(_)),
            "{broken:?}: {outcome:?}"
        );
        assert!(!outcome.is_done());
        assert!(!machine.marked(), "{broken:?}: tried again at the next run");
        assert_eq!(
            fs::read_to_string(machine.paths().own_user.unwrap()).unwrap(),
            broken
        );
    }
}

#[test]
fn a_shell_file_that_cannot_be_told_keeps_the_move_for_later() {
    for shell in ["", "{oops", "[]"] {
        let machine = Machine::new();
        machine.shell_user(shell);
        assert!(
            matches!(machine.move_now(), MoveOutcome::Kept(_)),
            "{shell:?}"
        );
        assert!(!machine.marked(), "{shell:?}");
        assert_eq!(machine.own_user_on_disk(), None);
    }
}

#[test]
fn a_marker_that_cannot_be_made_keeps_the_move_for_later() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    // A file where the marker's folder goes.
    let marker = machine.paths().move_marker.unwrap();
    machine.put(marker.parent().unwrap(), "x");
    assert!(matches!(machine.move_now(), MoveOutcome::Kept(_)));
}

#[test]
fn the_move_leaves_no_temporary_file_behind() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    assert_eq!(machine.move_now(), MoveOutcome::Moved);
    let own = machine.paths().own_user.unwrap();
    let names: Vec<_> = fs::read_dir(own.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["desktop-sync.json"]);
}

/// The move is not active: `load` never runs it, writes nothing, and
/// always reads the shell's user keys under the user file, so a change
/// there is seen at the next load.
#[test]
fn load_never_moves_and_always_reads_the_shell_user_keys() {
    let machine = Machine::new();
    let shell = r#"{"i18n":{"language":"fr"},"desktopSync":{"enabled":false,"x11Scale":"off"}}"#;
    machine.shell_user(shell);
    let loaded = load(&machine.paths());
    assert_eq!(
        loaded.config,
        with(json!({"enabled": false, "x11Scale": "off"}))
    );
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    assert!(!machine.marked());
    assert_eq!(machine.own_user_on_disk(), None);
    assert_eq!(
        fs::read_to_string(machine.paths().shell_user.unwrap()).unwrap(),
        shell
    );

    machine.own_user(r#"{"desktopSync":{"x11Scale":"fixed"}}"#);
    assert_eq!(
        load(&machine.paths()).config,
        with(json!({"enabled": false, "x11Scale": "fixed"})),
        "the user file wins key by key"
    );

    machine.shell_user(r#"{"desktopSync":{"enabled":true,"targets":{"zen":true}}}"#);
    assert_eq!(
        load(&machine.paths()).config,
        with(json!({"x11Scale": "fixed", "targets": {"zen": true}})),
        "a change in the shell's user keys is seen"
    );
    assert!(!machine.marked());
}

/// A marker left by an earlier build changes nothing: the shell's user
/// keys are still read.
#[test]
fn load_reads_the_shell_user_keys_even_with_a_marker() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    machine.put(&machine.paths().move_marker.unwrap(), "");
    assert_eq!(
        load(&machine.paths()).config,
        with(json!({"enabled": false}))
    );
}

#[test]
fn load_without_a_state_folder_keeps_reading_the_shell() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":false}}"#);
    let paths = ConfigPaths::under(&machine.root(), Some(&machine.config_home()), None);
    let loaded = load(&paths);
    assert_eq!(loaded.config, with(json!({"enabled": false})));
    assert_eq!(machine.own_user_on_disk(), None);
}

// -- The system switches --

#[test]
fn the_system_switch_is_off_unless_etc_turns_it_on() {
    let machine = Machine::new();
    machine.shell_user(r#"{"desktopSync":{"enabled":true}}"#);
    machine.own_user(r#"{"desktopSync":{"enabled":true,"targets":{"zen":true}}}"#);
    let switches = system_switches(&machine.paths());
    assert!(!switches.enabled, "the built-in default never turns it on");
    assert_eq!(
        Value::Object(switches.targets.clone()),
        defaults()["targets"],
        "the user files are never read"
    );
    assert!(!machine.marked(), "nothing is moved");

    machine.shell_system(r#"{"desktopSync":{"enabled":true,"targets":{"icons":false}}}"#);
    let switches = system_switches(&machine.paths());
    assert!(switches.enabled, "the shell's /etc layer still carries it");
    assert_eq!(switches.targets["icons"], false);

    machine.own_system(r#"{"desktopSync":{"enabled":false,"targets":{"zen":true}}}"#);
    let switches = system_switches(&machine.paths());
    assert!(!switches.enabled, "/etc/hyprnux/desktop-sync.json beats it");
    assert_eq!(switches.targets["icons"], false);
    assert_eq!(switches.targets["zen"], true);

    machine.own_system(r#"{"desktopSync":{"enabled":"yes"}}"#);
    assert!(!system_switches(&machine.paths()).enabled);

    machine.own_system("{oops");
    let switches = system_switches(&machine.paths());
    assert_eq!(switches.errors.len(), 1, "a broken file is an error");
    assert!(switches.errors[0].contains("desktop-sync.json cannot be used"));
}

/// The paths, under `prefix`, where `ours` and `theirs` differ: a value
/// that is not the same (numbers compared as numbers, so `1` is `1.0`), or a
/// key only one of them has.
fn differing_keys(prefix: &str, ours: &Value, theirs: &Value, out: &mut Vec<String>) {
    match (ours.as_object(), theirs.as_object()) {
        (Some(ours), Some(theirs)) => {
            let mut keys: Vec<&String> = ours.keys().chain(theirs.keys()).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                match (ours.get(key), theirs.get(key)) {
                    (Some(a), Some(b)) => differing_keys(&path, a, b, out),
                    _ => out.push(path),
                }
            }
        }
        _ => {
            let same = match (ours.as_f64(), theirs.as_f64()) {
                (Some(a), Some(b)) => a == b,
                _ => ours == theirs,
            };
            if !same {
                out.push(prefix.to_string());
            }
        }
    }
}

/// Some tests compare this crate against files of the Hyprnux meta
/// repository, `relative` being a path from its root. Two places are tried,
/// in this order, for the crate folder `manifest`:
/// - next to the crate, in a folder exported by Hyprnux's packaging tooling,
///   where the meta repository's `packages/<name>` folders sit next to this
///   crate: only for a `relative` under `packages/`, without that prefix;
/// - three folders up, in the meta repository itself, where this crate sits
///   at `components/hyprnux-toolkit/hyprnux-desktop-sync`.
///
/// Returns the first one `exists` says is there, or `None` when neither is
/// (the public repository alone), in which case the test is skipped.
fn meta_file_at(
    manifest: &Path,
    relative: &str,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let next_to = manifest
        .parent()
        .zip(relative.strip_prefix("packages/"))
        .map(|(parent, rest)| parent.join(rest));
    let above = manifest.ancestors().nth(3).map(|root| root.join(relative));
    [next_to, above]
        .into_iter()
        .flatten()
        .find(|path| exists(path))
}

/// [`meta_file_at`] for this crate: the file when it is there, or `None`
/// after printing the line that says the calling test is skipped.
fn meta_file(relative: &str) -> Option<PathBuf> {
    let found = meta_file_at(
        Path::new(env!("CARGO_MANIFEST_DIR")),
        relative,
        Path::exists,
    );
    if found.is_none() {
        eprintln!("skipped: {relative} is only in the Hyprnux meta repository");
    }
    found
}

/// `meta_file_at` on made-up layouts: the file next to the crate is found and
/// wins over the one three folders up, the one three folders up is found when
/// it is the only one, a path outside `packages/` has no place next to the
/// crate, and `None` comes back when nothing is there.
#[test]
fn meta_file_tries_next_to_the_crate_then_three_folders_up() {
    let relative = "packages/x/f";

    // An exported folder: the file sits next to the crate.
    let exported = Path::new("/v/packages/c");
    let next_to = Path::new("/v/packages/x/f");
    let found = meta_file_at(exported, relative, |p: &Path| p == next_to);
    assert_eq!(found.as_deref(), Some(next_to));

    // The meta repository: the file is three folders up.
    let meta = Path::new("/m/components/hyprnux-toolkit/c");
    let above = Path::new("/m/packages/x/f");
    let found = meta_file_at(meta, relative, |p: &Path| p == above);
    assert_eq!(found.as_deref(), Some(above));

    // Both there: the one next to the crate wins.
    let next_to_meta = Path::new("/m/components/hyprnux-toolkit/x/f");
    let found = meta_file_at(meta, relative, |p: &Path| p == next_to_meta || p == above);
    assert_eq!(found.as_deref(), Some(next_to_meta));

    // Outside `packages/`: only three folders up, even when everything exists.
    let found = meta_file_at(meta, "dir/f", |_: &Path| true);
    assert_eq!(found.as_deref(), Some(Path::new("/m/dir/f")));

    // Nothing there.
    assert_eq!(meta_file_at(meta, relative, |_: &Path| false), None);

    // Fewer than three folders above the crate: only the place next to it.
    let short = Path::new("/a/c");
    let found = meta_file_at(short, relative, |_: &Path| true);
    assert_eq!(found.as_deref(), Some(Path::new("/a/x/f")));
    assert_eq!(meta_file_at(short, "dir/f", |_: &Path| true), None);
}

/// The built-in defaults are the ones the shell's `config/default.json`
/// still carries under `desktopSync`, key by key. This test goes once the
/// shell no longer carries that key. The shell's file is in the Hyprnux meta
/// repository, three folders up, or in a folder exported by Hyprnux's
/// packaging tooling, where the meta repository's `packages/<name>` folders
/// sit next to this crate (`meta_file_at`). When it is in neither place (the
/// public repository alone), the test is skipped, with a line (`meta_file`).
#[test]
fn the_defaults_are_the_shells_default_json() {
    // hyprnux-inputs: packages/hyprnux-shell/config/default.json
    let Some(path) = meta_file("packages/hyprnux-shell/config/default.json") else {
        return;
    };
    let text =
        fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let shell: Value = serde_json::from_str(&text).expect("the shell's default.json is JSON");
    let Some(theirs) = shell.get("desktopSync") else {
        eprintln!("the shell's default.json has no desktopSync key: nothing to compare");
        return;
    };
    let mut differing = Vec::new();
    differing_keys("", &defaults(), theirs, &mut differing);
    assert!(
        differing.is_empty(),
        "config::defaults() and the desktopSync key of {} differ at: {}",
        path.display(),
        differing.join(", ")
    );
}

#[test]
fn differing_keys_names_each_difference() {
    let mut out = Vec::new();
    differing_keys(
        "",
        &json!({"a": true, "t": {"x": 1, "y": false}, "only": 1}),
        &json!({"a": true, "t": {"x": 1.0, "y": true}, "other": 2}),
        &mut out,
    );
    assert_eq!(out, vec!["only", "other", "t.y"]);
}
