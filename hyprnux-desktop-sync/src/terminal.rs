//! Foot terminal defaults (`target: "terminal"`): one marked
//! `include=` line in foot's own config, `foot/foot.ini` under
//! `$XDG_CONFIG_HOME`, that pulls Hyprnux's terminal defaults into it; and
//! foot following the desktop's light/dark mode.
//!
//! - foot reads `~/.config/foot/foot.ini`, and an `include=` line only counts
//!   in the main section, before the first `[section]` header: the
//!   [`Op::Line`] is inserted at [`LinePosition::Start`].
//! - The included file, `/usr/share/hyprnux/foot/hyprnux.ini`, is shipped by
//!   `hyprnux-configs`. This crate never reads or writes it. It holds
//!   foot's `[colors-dark]` and `[colors-light]` palettes.
//! - The marker is the line itself ([`Op::Line`] wants `line` to contain
//!   `marker`, and a restore removes whichever line of the file carries it),
//!   so the include line is the whole identity of the op: a restore removes
//!   the first line that contains it and nothing else.
//! - foot does not follow the desktop's light/dark mode by itself: it starts
//!   in its `initial-color-theme` (dark by default), switches its running
//!   windows to the dark palette on `SIGUSR1` and to the light one on
//!   `SIGUSR2`. So, only when the apply has a `dark` answer (like the
//!   `colors` and `zen` targets), two more ops follow the include line:
//!   - an [`Op::Line`] at the start of `foot.ini`,
//!     `initial-color-theme=dark|light # Hyprnux: follows the light/dark switch`,
//!     for the windows opened next. Its marker is the trailing comment
//!     ([`FOOT_THEME_MARKER`]), never the key, so a user's own
//!     `initial-color-theme=` line is never taken over (and, set after ours,
//!     it wins). foot accepts a comment after a value;
//!   - an [`Op::Signal`], `USR1` (dark) or `USR2` (light) to the processes
//!     named exactly `foot` ([`FOOT_PROCESS`]), for the windows already open
//!     (a `foot --server` switches all its windows). The shell sends it to its
//!     own account's processes only, when the mode changes.
//! - The on/off is the shell's per-target switch,
//!   `desktopSync.targets.terminal` (shell store): `true` in skel's
//!   `config.json` (new accounts already have the include line, from skel,
//!   and the shell then keeps it in sync), and `false` in `default.json` for
//!   the accounts that already exist: nothing changes for them. The
//!   shell must also list `terminal` in its `KNOWN_TARGETS` (and `signal` in
//!   its op kinds) for the ops to be applied at all.
//! - The shell only removes ops it applied itself (`DesktopSyncLogic.mjs`), so
//!   a first pass never strips the line skel gave a new account, and the state
//!   is never read back from `foot.ini`.
//! - Per-user only, like every [`Op::Line`] and [`Op::Signal`]:
//!   [`crate::render_system`] ignores them, so the `/etc` plan is what it was
//!   without this target.

use crate::ops::{FileBase, LinePosition, Op};

/// [`Op`]'s `target` for the op this module builds.
pub const TARGET_TERMINAL: &str = "terminal";

/// [`Op::Line`]'s `file` for foot's own config — relative to
/// `$XDG_CONFIG_HOME` ([`FileBase::Config`]). This crate only ever inserts
/// the `include=` line into it, never owns it outright.
pub const FOOT_INI_FILE: &str = "foot/foot.ini";

/// The `include=` line ([`Op::Line`]'s `line`, and its own `marker` too — see
/// this module's doc) that pulls the Hyprnux terminal defaults, installed by
/// `hyprnux-configs`, into `foot.ini`.
pub const FOOT_INCLUDE_LINE: &str = "include=/usr/share/hyprnux/foot/hyprnux.ini";

/// The marker of foot's light/dark line ([`foot_theme_line`]): a trailing
/// comment, so the op never matches a user's own `initial-color-theme=` line.
pub const FOOT_THEME_MARKER: &str = "# Hyprnux: follows the light/dark switch";

/// [`Op::Signal`]'s `process`: foot's exact process name (a `foot --server`
/// too; not `footclient`, whose windows the server draws).
pub const FOOT_PROCESS: &str = "foot";

/// foot's light/dark line for one mode:
/// `initial-color-theme=dark # Hyprnux: follows the light/dark switch`.
pub fn foot_theme_line(dark: bool) -> String {
    let theme = if dark { "dark" } else { "light" };
    format!("initial-color-theme={theme} {FOOT_THEME_MARKER}")
}

/// The signal that switches running foot windows to one mode: `USR1` to the
/// dark palette, `USR2` to the light one.
pub fn foot_theme_signal(dark: bool) -> &'static str {
    if dark {
        "USR1"
    } else {
        "USR2"
    }
}

/// The `terminal` ops:[`FOOT_INCLUDE_LINE`] at the start of
/// [`FOOT_INI_FILE`] always; then, only when `dark` is `Some(_)`, the
/// [`foot_theme_line`] at the start of the same file and the
/// [`foot_theme_signal`] to [`FOOT_PROCESS`]. Nothing but the shell's
/// per-target switch turns them on or off.
pub(crate) fn build_ops(dark: Option<bool>) -> Vec<Op> {
    let mut ops = vec![Op::Line {
        target: TARGET_TERMINAL.to_string(),
        base: FileBase::Config,
        file: FOOT_INI_FILE.to_string(),
        marker: FOOT_INCLUDE_LINE.to_string(),
        line: FOOT_INCLUDE_LINE.to_string(),
        position: LinePosition::Start,
    }];
    if let Some(dark) = dark {
        ops.push(Op::Line {
            target: TARGET_TERMINAL.to_string(),
            base: FileBase::Config,
            file: FOOT_INI_FILE.to_string(),
            marker: FOOT_THEME_MARKER.to_string(),
            line: foot_theme_line(dark),
            position: LinePosition::Start,
        });
        ops.push(Op::Signal {
            target: TARGET_TERMINAL.to_string(),
            process: FOOT_PROCESS.to_string(),
            signal: foot_theme_signal(dark).to_string(),
        });
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{generate, generate_from, Inputs};
    use crate::system::render_system;
    use serde_json::json;

    /// The ops spelled out by hand, so the constants are checked against the
    /// contract and not against themselves.
    fn include() -> Op {
        Op::Line {
            target: "terminal".to_string(),
            base: FileBase::Config,
            file: "foot/foot.ini".to_string(),
            marker: "include=/usr/share/hyprnux/foot/hyprnux.ini".to_string(),
            line: "include=/usr/share/hyprnux/foot/hyprnux.ini".to_string(),
            position: LinePosition::Start,
        }
    }

    fn theme_line(theme: &str) -> Op {
        Op::Line {
            target: "terminal".to_string(),
            base: FileBase::Config,
            file: "foot/foot.ini".to_string(),
            marker: "# Hyprnux: follows the light/dark switch".to_string(),
            line: format!("initial-color-theme={theme} # Hyprnux: follows the light/dark switch"),
            position: LinePosition::Start,
        }
    }

    fn signal(name: &str) -> Op {
        Op::Signal {
            target: "terminal".to_string(),
            process: "foot".to_string(),
            signal: name.to_string(),
        }
    }

    /// What `dark` gives: the include line alone, or the include line, the
    /// light/dark line and the signal.
    fn expected(dark: Option<bool>) -> Vec<Op> {
        match dark {
            None => vec![include()],
            Some(true) => vec![include(), theme_line("dark"), signal("USR1")],
            Some(false) => vec![include(), theme_line("light"), signal("USR2")],
        }
    }

    fn target_of(op: &Op) -> &str {
        match op {
            Op::Gsettings { target, .. }
            | Op::Ini { target, .. }
            | Op::File { target, .. }
            | Op::Line { target, .. }
            | Op::Hyprctl { target, .. }
            | Op::Signal { target, .. }
            | Op::JsonKey { target, .. }
            | Op::Xrdb { target, .. } => target,
        }
    }

    fn terminal_ops(ops: &[Op]) -> Vec<Op> {
        ops.iter()
            .filter(|op| target_of(op) == TARGET_TERMINAL)
            .cloned()
            .collect()
    }

    fn generate_with(
        appearance: &serde_json::Value,
        dark: Option<bool>,
        zen_profiles: &[String],
    ) -> Vec<Op> {
        generate_from(&Inputs {
            appearance,
            dark,
            palette: None,
            zen_profiles,
            hyprland_cursor: false,
            motion_bounce: None,
            glass_capable: true,
            x11: None,
        })
    }

    fn zen_profiles() -> Vec<String> {
        vec![
            ".zen/abcd.Default (release)".to_string(),
            ".zen/xyz.Other".to_string(),
        ]
    }

    #[test]
    fn the_constants_are_the_contract_values() {
        assert_eq!(TARGET_TERMINAL, "terminal");
        assert_eq!(FOOT_INI_FILE, "foot/foot.ini");
        assert_eq!(
            FOOT_INCLUDE_LINE,
            "include=/usr/share/hyprnux/foot/hyprnux.ini"
        );
        assert_eq!(
            FOOT_THEME_MARKER,
            "# Hyprnux: follows the light/dark switch"
        );
        assert_eq!(FOOT_PROCESS, "foot");
        assert_eq!(
            foot_theme_line(true),
            "initial-color-theme=dark # Hyprnux: follows the light/dark switch"
        );
        assert_eq!(
            foot_theme_line(false),
            "initial-color-theme=light # Hyprnux: follows the light/dark switch"
        );
        assert_eq!(foot_theme_signal(true), "USR1");
        assert_eq!(foot_theme_signal(false), "USR2");
    }

    #[test]
    fn build_ops_gives_the_include_line_then_the_light_dark_ops_with_exact_fields() {
        for dark in [None, Some(true), Some(false)] {
            assert_eq!(build_ops(dark), expected(dark), "dark {dark:?}");
        }
    }

    #[test]
    fn the_include_marker_is_the_line_itself() {
        let ops = build_ops(None);
        let Op::Line { marker, line, .. } = &ops[0] else {
            panic!("expected a Line op");
        };
        assert!(line.contains(marker.as_str()));
        assert_eq!(marker, line);
        assert_eq!(marker, FOOT_INCLUDE_LINE);
        assert!(!line.contains('\n'));
    }

    /// The light/dark line's marker is its trailing comment: it is in the
    /// line, it is not the include line's, and a user's own
    /// `initial-color-theme=` line (which has no such comment) never carries it.
    #[test]
    fn the_theme_marker_is_the_trailing_comment_only() {
        for dark in [true, false] {
            let ops = build_ops(Some(dark));
            let Op::Line { marker, line, .. } = &ops[1] else {
                panic!("expected a Line op");
            };
            assert!(line.ends_with(marker.as_str()));
            assert!(marker.starts_with('#'));
            assert!(!marker.contains("initial-color-theme"));
            assert!(!FOOT_INCLUDE_LINE.contains(marker.as_str()));
            assert!(!line.contains(FOOT_INCLUDE_LINE));
            assert!(!line.contains('\n'));
            for own in [
                "initial-color-theme=light",
                "initial-color-theme=dark  # mine",
            ] {
                assert!(!own.contains(marker.as_str()));
            }
        }
    }

    #[test]
    fn generate_emits_the_terminal_ops_exactly_once_for_a_default_input() {
        for dark in [None, Some(true), Some(false)] {
            let ops = generate(&json!({}), dark);
            assert_eq!(terminal_ops(&ops), expected(dark), "dark {dark:?}");
        }
    }

    #[test]
    fn they_come_right_before_the_code_ops_whatever_the_other_inputs() {
        let zen = zen_profiles();
        let no_zen: &[String] = &[];
        let appearances = [
            json!({}),
            json!({"reduceMotion": true, "roundness": 0.5, "glass": false}),
        ];
        for appearance in &appearances {
            for dark in [None, Some(true), Some(false)] {
                for profiles in [no_zen, zen.as_slice()] {
                    let ops = generate_with(appearance, dark, profiles);
                    let what = format!("dark {dark:?}, {} zen profiles", profiles.len());
                    let want = expected(dark);
                    // Only the `code` ops come after them.
                    let end = ops.len() - crate::code::build_ops().len();
                    assert_eq!(ops[end..], crate::code::build_ops()[..], "{what}");
                    assert_eq!(ops[end - want.len()..end], want[..], "{what}");
                    assert_eq!(terminal_ops(&ops), want, "{what}");
                }
            }
        }
    }

    #[test]
    fn they_come_after_the_zen_ops() {
        let zen = zen_profiles();
        let ops = generate_with(&json!({}), Some(true), &zen);
        let end = ops.len() - crate::code::build_ops().len();
        let first = end - expected(Some(true)).len();
        assert_eq!(ops[first..end], expected(Some(true))[..]);
        for op in &ops[first - zen.len()..first] {
            assert!(
                matches!(op, Op::Line { target, .. } if target == crate::zen::TARGET_ZEN),
                "{op:?}"
            );
        }
    }

    #[test]
    fn render_system_ignores_the_ops() {
        for dark in [None, Some(true), Some(false)] {
            let alone = render_system(&build_ops(dark));
            assert!(alone.files.is_empty(), "dark {dark:?}");
            assert!(!alone.dconf_update, "dark {dark:?}");

            let ops = generate(&json!({}), dark);
            let without: Vec<Op> = ops
                .iter()
                .filter(|op| target_of(op) != TARGET_TERMINAL)
                .cloned()
                .collect();
            assert_eq!(without.len() + expected(dark).len(), ops.len());
            assert_eq!(render_system(&ops), render_system(&without));
        }
    }

    #[test]
    fn wire_shapes_match_the_readme_examples() {
        let wire: Vec<serde_json::Value> = build_ops(Some(false))
            .iter()
            .map(|op| serde_json::to_value(op).unwrap())
            .collect();
        assert_eq!(
            wire,
            vec![
                json!({
                    "kind": "line",
                    "target": "terminal",
                    "base": "config",
                    "file": "foot/foot.ini",
                    "marker": "include=/usr/share/hyprnux/foot/hyprnux.ini",
                    "line": "include=/usr/share/hyprnux/foot/hyprnux.ini",
                    "position": "start",
                }),
                json!({
                    "kind": "line",
                    "target": "terminal",
                    "base": "config",
                    "file": "foot/foot.ini",
                    "marker": "# Hyprnux: follows the light/dark switch",
                    "line": "initial-color-theme=light # Hyprnux: follows the light/dark switch",
                    "position": "start",
                }),
                json!({
                    "kind": "signal",
                    "target": "terminal",
                    "process": "foot",
                    "signal": "USR2",
                }),
            ]
        );
        let back: Op = serde_json::from_value(wire[2].clone()).unwrap();
        assert_eq!(back, signal("USR2"));
    }
}
