//! End-to-end tests against the compiled binary: stdin -> stdout/exit-code
//! contract that lives in `main.rs`'s own orchestration, not in a single
//! pure function in `src/lib.rs`.
//!
//! **Never against the real `$HOME`**: every spawned process gets `HOME`/
//! `XDG_STATE_HOME`/`XDG_CONFIG_HOME` pointed at a fresh [`ScratchDir`] of its
//! own, removed once the process has exited — a payload that omits
//! `"palette"`/`"zenProfiles"` makes `main.rs` read `$HOME/.zen/profiles.ini`
//! and `$XDG_STATE_HOME/hyprnux/palette.json` for real, and this file must
//! never let that land on whoever's actual home directory is running the
//! tests.

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use hyprnux_appearance::testing::ScratchDir;

fn bin_in(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hyprnux-desktop-sync"));
    cmd.env("HOME", home)
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env_remove("HYPRNUX_PALETTE_FILE");
    cmd
}

fn run_in(home: &Path, input: &str) -> Output {
    let mut child = bin_in(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hyprnux-desktop-sync");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait for binary")
}

/// The binary run with `args` and no stdin, in an empty home of its own.
fn output_of(args: &[&str]) -> Output {
    let home = ScratchDir::new("desktop-sync-cli");
    bin_in(home.path())
        .args(args)
        .output()
        .expect("run hyprnux-desktop-sync")
}

/// The binary fed `input`, in an empty home of its own: the "nothing found"
/// discovery path, by construction.
fn run(input: &str) -> Output {
    let home = ScratchDir::new("desktop-sync-cli");
    run_in(home.path(), input)
}

#[test]
fn valid_run_prints_ops_and_exits_zero() {
    let output = run(r#"{"appearance":{},"dark":true}"#);

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim_end()).unwrap();
    let ops = parsed["ops"].as_array().expect("ops is an array");
    assert!(!ops.is_empty());
    assert!(stdout.ends_with('\n'));
}

#[test]
fn missing_appearance_and_dark_default_to_empty_object_and_null() {
    let output = run(r#"{}"#);

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim_end()).unwrap();
    let ops = parsed["ops"].as_array().expect("ops is an array");
    // `dark: null` -> no theme-only keys among the ops.
    assert!(!ops
        .iter()
        .any(|op| op.get("key").and_then(|k| k.as_str()) == Some("color-scheme")));
}

/// Stdin's `hyprlandCursor: true` adds the cursor block to
/// desktop.lua; without it (or with a non-bool) there is none.
#[test]
fn hyprland_cursor_true_adds_the_cursor_block_to_desktop_lua() {
    let desktop_lua = |input: &str| {
        let output = run(input);
        assert!(output.status.success());
        let parsed: serde_json::Value =
            serde_json::from_str(String::from_utf8(output.stdout).unwrap().trim_end()).unwrap();
        parsed["ops"]
            .as_array()
            .expect("ops is an array")
            .iter()
            .find(|op| op["path"] == "hypr/hyprnux/desktop.lua")
            .and_then(|op| op["content"].as_str())
            .expect("desktop.lua op present")
            .to_string()
    };
    let with = desktop_lua(r#"{"appearance":{"cursorSize":32},"hyprlandCursor":true}"#);
    assert!(
        with.contains("    cursor = {\n        theme = \"Hyprnux\",\n        size = 32,\n    },\n")
    );
    let without = desktop_lua(r#"{"appearance":{"cursorSize":32}}"#);
    assert!(!without.contains("cursor"));
    let not_bool = desktop_lua(r#"{"appearance":{"cursorSize":32},"hyprlandCursor":"yes"}"#);
    assert_eq!(not_bool, without);
}

#[test]
fn invalid_json_exits_two_with_empty_stdout() {
    let output = run("not json");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn non_object_json_exits_two_with_empty_stdout() {
    let output = run("[1, 2, 3]");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn dark_wrong_type_exits_two_with_empty_stdout() {
    let output = run(r#"{"appearance":{},"dark":"yes"}"#);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn help_flag_prints_usage_to_stdout_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let output = output_of(&[flag]);
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        // The generator's 4 lines, then `--config` and `--apply-system`
        // each after a blank line.
        assert_eq!(stdout.lines().count(), 11, "flag {flag:?}: {stdout:?}");
        // A settings file that cannot be used fails both commands.
        assert_eq!(stdout.matches("exit 3").count(), 2, "{stdout:?}");
    }
}

#[test]
fn unknown_flag_exits_two_with_usage_on_stderr() {
    let output = output_of(&["--bogus"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

// --- `palette`/`zenProfiles` stdin keys -----------------------------------

fn ops_of(output: &Output) -> Vec<serde_json::Value> {
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim_end()).unwrap();
    parsed["ops"].as_array().expect("ops is an array").clone()
}

#[test]
fn explicit_zen_profiles_produce_zen_line_ops() {
    let output = run(r#"{"appearance":{},"dark":true,"palette":null,
            "zenProfiles":[".zen/abcd.Default (release)"]}"#);
    let ops = ops_of(&output);
    let zen_op = ops
        .iter()
        .find(|op| op["target"] == "zen")
        .expect("a zen op is present");
    assert_eq!(zen_op["kind"], "line");
    assert_eq!(zen_op["base"], "home");
    assert_eq!(zen_op["file"], ".zen/abcd.Default (release)/user.js");
    assert!(zen_op["line"]
        .as_str()
        .unwrap()
        .contains("zen.theme.accent-color"));
}

#[test]
fn empty_zen_profiles_array_means_explicitly_no_zen_ops() {
    let output = run(r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#);
    let ops = ops_of(&output);
    assert!(!ops.iter().any(|op| op["target"] == "zen"));
}

#[test]
fn explicit_palette_object_moves_the_accent_when_source_is_wallpaper() {
    let payload = serde_json::json!({
        "appearance": {"colorScheme": {"source": "wallpaper"}},
        "dark": true,
        "zenProfiles": [],
        "palette": {
            "version": 1,
            "light": {"primary": "#8B5000"},
            "dark": {"primary": "#FFB870"},
        },
    });
    let default_output = run(r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#);
    let with_palette_output = run(&payload.to_string());

    // The accent reaches the third-party apps through qt-style.json's colors.
    let qt_style = |output: &std::process::Output| {
        ops_of(output)
            .into_iter()
            .find(|op| op["path"] == "hyprnux/qt-style.json")
            .expect("qt-style.json op present")["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let default_style = qt_style(&default_output);
    let palette_style = qt_style(&with_palette_output);

    assert_ne!(default_style, palette_style);
}

#[test]
fn missing_zen_profiles_discovers_from_home_zen_profiles_ini() {
    let home = ScratchDir::new("desktop-sync-cli-zen");
    let zen_dir = home.path().join(".zen");
    std::fs::create_dir_all(&zen_dir).unwrap();
    std::fs::write(
        zen_dir.join("profiles.ini"),
        "[Profile0]\nPath=discovered.Default\n",
    )
    .unwrap();

    let output = run_in(
        home.path(),
        r#"{"appearance":{},"dark":true,"palette":null}"#,
    );
    let ops = ops_of(&output);

    let zen_op = ops
        .iter()
        .find(|op| op["target"] == "zen")
        .expect("the discovered profile produced a zen op");
    assert_eq!(zen_op["file"], ".zen/discovered.Default/user.js");
}

#[test]
fn missing_zen_profiles_ini_discovers_nothing() {
    // A freshly created scratch home has no `.zen` directory at all.
    let home = ScratchDir::new("desktop-sync-cli-zen-empty");

    let output = run_in(
        home.path(),
        r#"{"appearance":{},"dark":true,"palette":null}"#,
    );
    let ops = ops_of(&output);
    assert!(!ops.iter().any(|op| op["target"] == "zen"));
}

// --- The terminal target ---------------------------------------------------

/// foot's `include=` line is always a `terminal` op, the first of them: whatever
/// `dark` and the Zen profiles are, no stdin key gates it. With a `dark` answer
/// foot's `initial-color-theme=` line and the signal to the running
/// foot windows follow it; without one, the include line alone. Only the
/// three `code` ops, the same whatever the input, come after them.
#[test]
fn the_terminal_ops_then_the_code_ops_close_the_list() {
    let inputs = [
        (r#"{"appearance":{}}"#, None),
        (
            r#"{"appearance":{},"dark":null,"palette":null,"zenProfiles":null}"#,
            None,
        ),
        (
            r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#,
            Some(true),
        ),
        (
            r#"{"appearance":{},"dark":false,"palette":null,"zenProfiles":[".zen/abcd.Default"]}"#,
            Some(false),
        ),
    ];
    for (input, dark) in inputs {
        let ops = ops_of(&run(input));
        let terminal: Vec<&serde_json::Value> =
            ops.iter().filter(|op| op["target"] == "terminal").collect();
        let mut want = vec![serde_json::json!({
            "kind": "line",
            "target": "terminal",
            "base": "config",
            "file": "foot/foot.ini",
            "marker": "include=/usr/share/hyprnux/foot/hyprnux.ini",
            "line": "include=/usr/share/hyprnux/foot/hyprnux.ini",
            "position": "start",
        })];
        if let Some(dark) = dark {
            let (theme, signal) = if dark {
                ("dark", "USR1")
            } else {
                ("light", "USR2")
            };
            want.push(serde_json::json!({
                "kind": "line",
                "target": "terminal",
                "base": "config",
                "file": "foot/foot.ini",
                "marker": "# Hyprnux: follows the light/dark switch",
                "line": format!("initial-color-theme={theme} # Hyprnux: follows the light/dark switch"),
                "position": "start",
            }));
            want.push(serde_json::json!({
                "kind": "signal",
                "target": "terminal",
                "process": "foot",
                "signal": signal,
            }));
        }
        let got: Vec<serde_json::Value> = terminal.iter().map(|op| (*op).clone()).collect();
        assert_eq!(got, want, "{input}");
        let code: Vec<serde_json::Value> = ["Code - OSS", "Code", "VSCodium"]
            .iter()
            .map(|app| {
                serde_json::json!({
                    "kind": "jsonkey",
                    "target": "code",
                    "base": "config",
                    "dir": format!("{app}/User"),
                    "file": format!("{app}/User/settings.json"),
                    "key": "window.autoDetectColorScheme",
                    "value": "true",
                    "unlessKeys": ["workbench.colorTheme"],
                })
            })
            .collect();
        let end = ops.len() - code.len();
        assert_eq!(ops[end..], code[..], "{input}");
        assert_eq!(ops[end - want.len()..end], want[..], "{input}");
    }
}

// --- The values contract -----------------------------------------------

fn run_flag(flag: &str, input: &str) -> Output {
    let home = ScratchDir::new("desktop-sync-cli");
    let mut child = bin_in(home.path())
        .arg(flag)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn hyprnux-desktop-sync");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait for binary")
}

#[test]
fn theme_values_prints_the_contract_json() {
    let output = run_flag("--theme-values", r#"{"appearance":{},"palette":null}"#);

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with(
        "{\n  \"version\": 1,\n  \"glass\": true,\n  \"reduceMotion\": false,\n  \"secondaryButton\": \"flat\",\n  \"windowTitle\": false,\n  \"mode\": null,\n"
    ));
    assert!(stdout.ends_with("}\n"));
    let parsed: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(parsed["radii"]["large"], 16);
    assert_eq!(parsed["colors"]["dark"].as_object().unwrap().len(), 29);
    assert_eq!(parsed["colors"]["light"].as_object().unwrap().len(), 29);
}

#[test]
fn theme_values_ignores_dark_and_follows_glass() {
    let json = |input: &str| {
        let output = run_flag("--theme-values", input);
        assert!(output.status.success());
        serde_json::from_str::<serde_json::Value>(&String::from_utf8(output.stdout).unwrap())
            .unwrap()
    };
    let base = json(r#"{"appearance":{},"palette":null}"#);
    assert_eq!(
        base,
        json(r#"{"appearance":{},"palette":null,"dark":false}"#)
    );
    let opaque = json(r#"{"appearance":{},"palette":null,"glass":false}"#);
    assert_eq!(opaque["glass"], false);
    assert_ne!(opaque["colors"], base["colors"]);
}

#[test]
fn theme_values_rejects_a_wrong_typed_glass() {
    let output = run_flag("--theme-values", r#"{"appearance":{},"glass":"yes"}"#);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn glass_false_writes_opaque_surfaces_into_the_ops() {
    let qt_style = |input: &str| {
        let output = run(input);
        assert!(output.status.success());
        ops_of(&output)
            .into_iter()
            .find(|op| op["path"] == "hyprnux/qt-style.json")
            .expect("qt-style.json op present")
    };
    let glass = qt_style(r#"{"appearance":{},"dark":true,"palette":null}"#);
    assert_eq!(glass["base"], "state");
    assert_eq!(glass["target"], "colors");
    assert!(glass["content"]
        .as_str()
        .unwrap()
        .contains("\"glass\": true"));
    let opaque = qt_style(r#"{"appearance":{},"dark":true,"palette":null,"glass":false}"#);
    assert!(opaque["content"]
        .as_str()
        .unwrap()
        .contains("\"glass\": false"));

    let output = run(r#"{"appearance":{},"dark":true,"glass":1}"#);
    assert_eq!(output.status.code(), Some(2));
}

/// qt-style.json carries the resolved mode of the `dark` answer as
/// `systemMode`, right after the user's pin (`mode`, still null); the
/// `--theme-values` output has no such key.
#[test]
fn qt_style_json_carries_the_system_mode_of_dark() {
    for (dark, name) in [("true", "dark"), ("false", "light")] {
        let output = run(&format!(
            r#"{{"appearance":{{}},"dark":{dark},"palette":null,"zenProfiles":[]}}"#
        ));
        assert!(output.status.success());
        let content = ops_of(&output)
            .into_iter()
            .find(|op| op["path"] == "hyprnux/qt-style.json")
            .expect("qt-style.json op present")["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            content.contains(&format!(
                "  \"mode\": null,\n  \"systemMode\": \"{name}\",\n  \"exceptions\": "
            )),
            "dark {dark}"
        );
    }
    let output = run_flag("--theme-values", r#"{"appearance":{},"palette":null}"#);
    assert!(!String::from_utf8(output.stdout)
        .unwrap()
        .contains("systemMode"));
}

// --- The X11 apps' scale (Xft.dpi) ------------------------------------------------

/// The xrdb ops of a run, which must have succeeded.
fn xrdb_ops(input: &str) -> Vec<serde_json::Value> {
    let output = run(input);
    assert!(
        output.status.success(),
        "{input}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ops_of(&output)
        .into_iter()
        .filter(|op| op["kind"] == "xrdb")
        .collect()
}

fn xrdb_op(value: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "xrdb",
        "target": "xwayland",
        "resource": "Xft.dpi",
        "value": value,
    })
}

#[test]
fn x11_scale_adds_one_xrdb_op_last() {
    let cases = [
        (
            r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[],"x11Scale":{"mode":"auto"},"screenScales":[1.0,2.0]}"#,
            "192",
        ),
        (
            r#"{"appearance":{},"palette":null,"zenProfiles":[],"x11Scale":{"mode":"auto"},"screenScales":[1.25],"xwaylandZeroScaling":true}"#,
            "120",
        ),
        (
            r#"{"appearance":{},"palette":null,"zenProfiles":[],"x11Scale":{"mode":"auto"},"screenScales":[2],"xwaylandZeroScaling":false}"#,
            "96",
        ),
        (
            r#"{"appearance":{},"dark":false,"palette":null,"zenProfiles":[],"x11Scale":{"mode":"fixed","value":1.5}}"#,
            "144",
        ),
    ];
    for (input, value) in cases {
        assert_eq!(xrdb_ops(input), [xrdb_op(value)], "{input}");
        let ops = ops_of(&run(input));
        assert_eq!(ops.last(), Some(&xrdb_op(value)), "{input}");
    }
}

#[test]
fn no_x11_scale_or_no_screen_gives_no_xrdb_op() {
    for input in [
        r#"{"appearance":{},"dark":true,"palette":null,"zenProfiles":[]}"#,
        r#"{"appearance":{},"palette":null,"zenProfiles":[],"x11Scale":null,"screenScales":[2.0]}"#,
        r#"{"appearance":{},"palette":null,"zenProfiles":[],"x11Scale":{"mode":"auto"}}"#,
        r#"{"appearance":{},"palette":null,"zenProfiles":[],"x11Scale":{"mode":"auto"},"screenScales":[]}"#,
    ] {
        assert!(xrdb_ops(input).is_empty(), "{input}");
    }
}

#[test]
fn wrong_typed_x11_keys_exit_2() {
    for keys in [
        r#""x11Scale":"auto""#,
        r#""x11Scale":{"mode":"big"}"#,
        r#""x11Scale":{}"#,
        r#""x11Scale":{"mode":"fixed"}"#,
        r#""x11Scale":{"mode":"fixed","value":"1.5"}"#,
        r#""screenScales":2"#,
        r#""screenScales":[1,"2"]"#,
        r#""screenScales":null"#,
        r#""xwaylandZeroScaling":"yes""#,
        r#""xwaylandZeroScaling":null"#,
    ] {
        let output = run(&format!(
            r#"{{"appearance":{{}},"palette":null,"zenProfiles":[],{keys}}}"#
        ));
        assert_eq!(output.status.code(), Some(2), "{keys}");
        assert!(output.stdout.is_empty(), "{keys}");
    }
}
