//! End-to-end tests of `--config` and `--apply-system` against the compiled
//! binary. Every run gets a scratch home and a scratch `--root` of
//! its own: never the real `/etc`, `~/.config` or `~/.local/state`.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use hyprnux_appearance::testing::ScratchDir;
use serde_json::{json, Value};

struct Machine {
    dir: ScratchDir,
}

impl Machine {
    fn new() -> Self {
        Self {
            dir: ScratchDir::new("desktop-sync-commands"),
        }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("root")
    }

    fn at(&self, path: &str) -> PathBuf {
        if let Some(etc) = path.strip_prefix('/') {
            self.root().join(etc)
        } else {
            self.home().join(path)
        }
    }

    fn put(&self, path: &str, text: &str) {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // The system folders must not be writable by group or others,
        // whatever this run's umask.
        if let Ok(rest) = path.parent().unwrap().strip_prefix(self.root()) {
            let mut folder = self.root();
            let mut folders = vec![folder.clone()];
            for part in rest {
                folder.push(part);
                folders.push(folder.clone());
            }
            for folder in folders {
                fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.at(path)).ok()
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        fs::create_dir_all(self.home()).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_hyprnux-desktop-sync"))
            .args(args)
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.home().join(".config"))
            .env("XDG_STATE_HOME", self.home().join(".local/state"))
            .env_remove("HYPRNUX_PALETTE_FILE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn hyprnux-desktop-sync");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn config(&self) -> (Value, String) {
        let root = self.root();
        let output = self.run(&["--config", "--root", root.to_str().unwrap()], "");
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.ends_with('\n'));
        (
            serde_json::from_str(stdout.trim_end()).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

fn shell_defaults() -> Value {
    json!({
        "enabled": true,
        "targets": {
            "fonts": true, "theme": true, "hyprland": true, "icons": true, "cursor": true,
            "shape": true, "colors": true, "zen": false, "terminal": false, "code": true
        },
        "x11Scale": "auto",
        "x11ScaleValue": 1.0
    })
}

fn is_root() -> bool {
    let probe = ScratchDir::new("desktop-sync-commands-uid");
    fs::metadata(probe.path()).unwrap().uid() == 0
}

// -- --config --

#[test]
fn config_prints_the_settings_and_the_four_files_to_watch() {
    let machine = Machine::new();
    let (printed, stderr) = machine.config();
    assert_eq!(printed["desktopSync"], shell_defaults());
    let files: Vec<PathBuf> = printed["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| PathBuf::from(file.as_str().unwrap()))
        .collect();
    assert_eq!(
        files,
        [
            machine.at("/etc/hyprnux-shell/config.json"),
            machine.at("/etc/hyprnux/desktop-sync.json"),
            machine.at(".config/hyprnux-shell/config.json"),
            machine.at(".config/hyprnux/desktop-sync.json"),
        ]
    );
    assert_eq!(stderr, "");
}

/// With the move done: no shell config holds `desktopSync` any more, and the
/// desktop sync still runs, from its own defaults and files.
#[test]
fn config_runs_with_a_shell_config_without_desktop_sync() {
    let machine = Machine::new();
    machine.put(
        "/etc/hyprnux-shell/config.json",
        r#"{"hyprglass":{"enabled":true}}"#,
    );
    machine.put(
        ".config/hyprnux-shell/config.json",
        r#"{"i18n":{"language":"fr"}}"#,
    );
    let (printed, stderr) = machine.config();
    assert_eq!(printed["desktopSync"], shell_defaults());
    assert_eq!(stderr, "");

    machine.put(
        "/etc/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"x11Scale":"off"}}"#,
    );
    machine.put(
        ".config/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"targets":{"terminal":true}}}"#,
    );
    let (printed, _) = machine.config();
    assert_eq!(printed["desktopSync"]["x11Scale"], "off");
    assert_eq!(printed["desktopSync"]["targets"]["terminal"], true);
    assert_eq!(printed["desktopSync"]["targets"]["fonts"], true);

    // The generator itself never needed the key either.
    let output = machine.run(
        &[],
        r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#,
    );
    assert!(output.status.success());
}

const MARKER: &str = ".local/state/hyprnux/desktop-sync/shell-desktop-sync-moved";
const SHELL_USER: &str = ".config/hyprnux-shell/config.json";
const OWN_USER: &str = ".config/hyprnux/desktop-sync.json";

/// The move is not active: no command moves the shell's user keys, makes
/// the marker or `desktop-sync.json`, or changes the shell's file, and
/// `--config` reads the shell's key every time.
#[test]
fn no_command_moves_the_shell_keys() {
    let machine = Machine::new();
    let shell = r#"{"i18n":{"language":"fr"},"pets":{"enabled":true},"desktopSync":{"enabled":false,"x11Scale":"fixed","x11ScaleValue":1.5,"targets":{"zen":true,"icons":false}}}"#;
    machine.put(SHELL_USER, shell);
    let root = machine.root();
    let root = root.to_str().unwrap();
    for _ in 0..3 {
        let (printed, stderr) = machine.config();
        assert_eq!(stderr, "");
        assert_eq!(printed["desktopSync"]["enabled"], false);
        assert_eq!(printed["desktopSync"]["x11Scale"], "fixed");
        assert_eq!(printed["desktopSync"]["x11ScaleValue"], 1.5);
        assert_eq!(printed["desktopSync"]["targets"]["zen"], true);
        assert_eq!(printed["desktopSync"]["targets"]["icons"], false);
        assert_eq!(printed["desktopSync"]["targets"]["fonts"], true);
    }
    for args in [
        &[][..],
        &["--theme-values"],
        &["--apply-system", "--dry-run", "--root", root],
    ] {
        let output = machine.run(args, REQUEST);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    assert!(!machine.at(MARKER).exists(), "no marker");
    assert!(!machine.at(".local/state/hyprnux").exists());
    assert!(!machine.at(OWN_USER).exists(), "no desktop-sync.json");
    assert!(!machine.at(".config/hyprnux").exists());
    assert_eq!(
        fs::read(machine.at(SHELL_USER)).unwrap(),
        shell.as_bytes(),
        "the shell's file is never changed"
    );
}

#[test]
fn config_sees_a_change_of_the_shell_key_at_the_next_run() {
    let machine = Machine::new();
    machine.put(
        SHELL_USER,
        r#"{"desktopSync":{"enabled":false,"targets":{"zen":true}}}"#,
    );
    let (printed, _) = machine.config();
    assert_eq!(printed["desktopSync"]["enabled"], false);
    assert_eq!(printed["desktopSync"]["targets"]["zen"], true);

    machine.put(
        SHELL_USER,
        r#"{"desktopSync":{"enabled":true,"x11Scale":"off"}}"#,
    );
    let (printed, _) = machine.config();
    assert_eq!(printed["desktopSync"]["enabled"], true);
    assert_eq!(printed["desktopSync"]["x11Scale"], "off");
    assert_eq!(printed["desktopSync"]["targets"]["zen"], false);
    assert!(!machine.at(MARKER).exists());
}

/// The cascade, key by key: the user's `desktop-sync.json` beats the
/// shell's user key, which beats `/etc/hyprnux/desktop-sync.json`.
#[test]
fn config_layers_own_file_over_shell_key_over_etc_file() {
    let machine = Machine::new();
    machine.put(
        "/etc/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"enabled":false,"x11Scale":"off","x11ScaleValue":2,"targets":{"zen":true,"terminal":true}}}"#,
    );
    machine.put(
        SHELL_USER,
        r#"{"desktopSync":{"x11Scale":"fixed","x11ScaleValue":1.25,"targets":{"zen":false}}}"#,
    );
    machine.put(
        OWN_USER,
        r#"{"desktopSync":{"x11ScaleValue":2.5,"targets":{"icons":false}}}"#,
    );
    let (printed, stderr) = machine.config();
    assert_eq!(stderr, "");
    let sync = &printed["desktopSync"];
    assert_eq!(sync["enabled"], false, "/etc alone sets it");
    assert_eq!(sync["x11Scale"], "fixed", "the shell key beats /etc");
    assert_eq!(sync["x11ScaleValue"], 2.5, "the own file beats both");
    assert_eq!(sync["targets"]["zen"], false, "the shell key beats /etc");
    assert_eq!(sync["targets"]["terminal"], true, "/etc alone sets it");
    assert_eq!(
        sync["targets"]["icons"], false,
        "the own file alone sets it"
    );
    assert_eq!(sync["targets"]["fonts"], true, "the default");
}

/// A marker left by an earlier build changes nothing: the shell's user
/// key is still read, and nothing else is written.
#[test]
fn config_reads_the_shell_key_even_with_a_marker() {
    let machine = Machine::new();
    machine.put(MARKER, "");
    machine.put(
        SHELL_USER,
        r#"{"desktopSync":{"enabled":false,"targets":{"code":false}}}"#,
    );
    let (printed, stderr) = machine.config();
    assert_eq!(stderr, "");
    assert_eq!(printed["desktopSync"]["enabled"], false);
    assert_eq!(printed["desktopSync"]["targets"]["code"], false);
    assert!(!machine.at(OWN_USER).exists());
    assert_eq!(machine.read(MARKER).unwrap(), "");
}

/// `--config` with one file that is there but cannot be used: exit 3,
/// nothing on stdout, one line on stderr naming the file and why.
fn assert_config_refuses(machine: &Machine, path: &str, reason: &str) {
    let root = machine.root();
    let output = machine.run(&["--config", "--root", root.to_str().unwrap()], "");
    assert_eq!(output.status.code(), Some(3), "{path}: {output:?}");
    assert!(output.stdout.is_empty(), "{path}: nothing on stdout");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let named = format!(
        "hyprnux-desktop-sync: {} cannot be used: ",
        machine.at(path).display()
    );
    assert!(
        stderr.starts_with(&named) && stderr.contains(reason) && stderr.lines().count() == 1,
        "{path}: {stderr}"
    );
}

#[test]
fn config_fails_on_a_file_that_is_there_but_cannot_be_used() {
    for (path, text, reason) in [
        ("/etc/hyprnux-shell/config.json", "{broken", "invalid JSON"),
        // A file read halfway through a write that is not atomic.
        (
            SHELL_USER,
            r#"{"desktopSync":{"enabled":false,"targets":{"#,
            "invalid JSON",
        ),
        (SHELL_USER, "", "empty"),
        (SHELL_USER, "[]", "not a JSON object"),
        ("/etc/hyprnux/desktop-sync.json", "{broken", "invalid JSON"),
        (OWN_USER, "  \n", "empty"),
        (OWN_USER, "3", "not a JSON object"),
        (
            OWN_USER,
            r#"{"version":2,"desktopSync":{"enabled":false}}"#,
            "version",
        ),
        (OWN_USER, r#"{"desktopSync":[]}"#, "desktopSync"),
    ] {
        let machine = Machine::new();
        machine.put(SHELL_USER, r#"{"desktopSync":{"enabled":false}}"#);
        machine.put(path, text);
        assert_config_refuses(&machine, path, reason);
    }

    let machine = Machine::new();
    let padding = " ".repeat(64 * 1024);
    machine.put(
        OWN_USER,
        &format!(r#"{{"desktopSync":{{"enabled":false}}}}{padding}"#),
    );
    assert_config_refuses(&machine, OWN_USER, "too large");

    let machine = Machine::new();
    fs::create_dir_all(machine.at(OWN_USER)).unwrap();
    assert_config_refuses(&machine, OWN_USER, "not a regular file");

    if !is_root() {
        let machine = Machine::new();
        machine.put(SHELL_USER, r#"{"desktopSync":{"enabled":false}}"#);
        fs::set_permissions(machine.at(SHELL_USER), fs::Permissions::from_mode(0o000)).unwrap();
        assert_config_refuses(&machine, SHELL_USER, "denied");
    }
}

#[test]
fn config_still_answers_when_a_file_is_missing_or_has_no_desktop_sync_key() {
    let machine = Machine::new();
    let (printed, stderr) = machine.config();
    assert_eq!(stderr, "");
    assert_eq!(printed["desktopSync"], shell_defaults());

    machine.put(SHELL_USER, r#"{"bar":{"height":30}}"#);
    machine.put("/etc/hyprnux-shell/config.json", "{}");
    let (printed, stderr) = machine.config();
    assert_eq!(stderr, "");
    assert_eq!(printed["desktopSync"], shell_defaults());
}

#[test]
fn config_refuses_a_relative_root_or_a_stray_option() {
    let machine = Machine::new();
    for args in [
        &["--config", "--root", "etc"][..],
        &["--config", "--root"],
        &["--config", "--dry-run"],
        &["--config", "--theme-values"],
        &["--apply-system", "--dry-run", "--dry-run"],
    ] {
        let output = machine.run(args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Usage:"));
    }
}

// -- --apply-system --

const REQUEST: &str = r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#;

#[test]
fn apply_system_refuses_unless_root() {
    if is_root() {
        return;
    }
    let machine = Machine::new();
    machine.put(
        "/etc/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"enabled":true}}"#,
    );
    let root = machine.root();
    let output = machine.run(
        &["--apply-system", "--root", root.to_str().unwrap()],
        REQUEST,
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("must run as root"), "{stderr}");
    assert!(!machine.at("/etc/gtk-3.0").exists(), "nothing is written");
}

#[test]
fn apply_system_dry_run_prints_the_plan_and_writes_nothing() {
    let machine = Machine::new();
    machine.put(
        "/etc/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"enabled":true,"targets":{"icons":false}}}"#,
    );
    // A user's own file never counts for every account.
    machine.put(
        ".config/hyprnux/desktop-sync.json",
        r#"{"desktopSync":{"enabled":false}}"#,
    );
    let root = machine.root();
    let output = machine.run(
        &[
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ],
        REQUEST,
    );
    assert!(output.status.success(), "{output:?}");
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["dryRun"], true);
    assert_eq!(printed["root"], root.to_str().unwrap());
    assert_eq!(printed["dconfUpdated"], false);
    let plan = &printed["plan"];
    assert_eq!(plan["enabled"], true);
    assert_eq!(plan["dconfUpdate"], true);
    let files = plan["files"].as_array().unwrap();
    let paths: Vec<_> = files
        .iter()
        .map(|file| PathBuf::from(file["path"].as_str().unwrap()))
        .collect();
    assert_eq!(
        paths,
        [
            machine.at("/etc/gtk-3.0/settings.ini"),
            machine.at("/etc/gtk-4.0/settings.ini"),
            machine.at("/etc/dconf/db/local.d/50-hyprnux"),
            machine.at("/etc/dconf/profile/user"),
        ]
    );
    let keyfile = files[2]["content"].as_str().unwrap();
    assert!(
        !keyfile.contains("icon-theme"),
        "targets from /etc are applied"
    );
    assert!(keyfile.contains("font-name"));
    assert!(!machine.at("/etc/gtk-3.0").exists());
    assert!(!machine.at("/etc/dconf").exists());
    assert!(
        !machine
            .at(".local/state/hyprnux/desktop-sync/shell-desktop-sync-moved")
            .exists(),
        "no user file is touched"
    );
}

#[test]
fn apply_system_is_off_unless_etc_turns_it_on() {
    let machine = Machine::new();
    machine.put(
        "/etc/hyprnux-shell/config.json",
        r#"{"hyprglass":{"enabled":true}}"#,
    );
    let root = machine.root();
    let output = machine.run(
        &[
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ],
        REQUEST,
    );
    assert!(output.status.success());
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["plan"]["enabled"], false);
    assert_eq!(printed["plan"]["files"], json!([]));

    // The shell's /etc layer still carries the machine-wide switch.
    machine.put(
        "/etc/hyprnux-shell/config.json",
        r#"{"desktopSync":{"enabled":true}}"#,
    );
    let output = machine.run(
        &[
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ],
        REQUEST,
    );
    let printed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(printed["plan"]["enabled"], true);
    assert_eq!(printed["plan"]["files"].as_array().unwrap().len(), 4);
}

#[test]
fn apply_system_rejects_a_bad_request_like_the_generator() {
    let machine = Machine::new();
    let root = machine.root();
    for request in [
        "{oops",
        "[]",
        r#"{"dark":3}"#,
        r#"{"glass":"no"}"#,
        r#"{"x11Scale":1}"#,
    ] {
        let output = machine.run(
            &[
                "--apply-system",
                "--dry-run",
                "--root",
                root.to_str().unwrap(),
            ],
            request,
        );
        assert_eq!(output.status.code(), Some(2), "{request}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn apply_system_refuses_an_etc_file_that_cannot_be_used_and_writes_nothing() {
    for path in [
        "/etc/hyprnux/desktop-sync.json",
        "/etc/hyprnux-shell/config.json",
    ] {
        let machine = Machine::new();
        machine.put(
            "/etc/hyprnux/desktop-sync.json",
            r#"{"desktopSync":{"enabled":true}}"#,
        );
        machine.put(path, r#"{"desktopSync":{"enabled":tr"#);
        let root = machine.root();
        let mut runs = vec![vec![
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ]];
        if is_root() {
            runs.push(vec!["--apply-system", "--root", root.to_str().unwrap()]);
        }
        for args in runs {
            let output = machine.run(&args, REQUEST);
            assert_eq!(output.status.code(), Some(3), "{path} {args:?}: {output:?}");
            assert!(output.stdout.is_empty(), "no plan is printed");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                stderr.starts_with(&format!(
                    "hyprnux-desktop-sync: {} cannot be used: invalid JSON",
                    machine.at(path).display()
                )),
                "{stderr}"
            );
            assert!(!machine.at("/etc/gtk-3.0").exists(), "nothing is written");
            assert!(!machine.at("/etc/gtk-4.0").exists());
            assert!(!machine.at("/etc/dconf").exists());
        }
    }

    // The user files are never read for every account, broken or not.
    let machine = Machine::new();
    machine.put(OWN_USER, "{broken");
    let root = machine.root();
    let output = machine.run(
        &[
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ],
        REQUEST,
    );
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn the_root_option_needs_no_root_folder_to_exist() {
    let machine = Machine::new();
    let root: &Path = &machine.root();
    assert!(!root.exists());
    let output = machine.run(
        &[
            "--apply-system",
            "--dry-run",
            "--root",
            root.to_str().unwrap(),
        ],
        REQUEST,
    );
    assert!(output.status.success());
}
