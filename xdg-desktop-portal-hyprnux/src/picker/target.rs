//! What the launcher accepts as a choice, and the line it prints for it.
//!
//! xdph reads the first line of the picker's standard output after
//! `[SELECTION]`: `<flags>/<target>`. The only flag is `r`, which asks xdph
//! for restore data; the targets are `screen:<name>`, `window:<handle>`, and
//! forms of workspaces and regions that this picker never offers. The shell
//! answers with a target in that same form; the launcher accepts one only if
//! it names something on the lists xdph gave (and, when the relay says what
//! the app asked for, something of a kind the app asked for), has no line
//! break in it, and is one of the two forms. Anything else is no choice at
//! all: nothing is printed.

use crate::lists::{handle_number, Lists};

/// The portal's source types, as the relay and the app say them.
pub const TYPE_SCREEN: u32 = 1;
pub const TYPE_WINDOW: u32 = 2;

/// A target longer than this is not one xdph's lists could produce.
const MAX_TARGET_LEN: usize = 4096;

/// A choice that stood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Screen(String),
    Window(u32),
}

impl Target {
    /// The target as xdph reads it.
    pub fn text(&self) -> String {
        match self {
            Target::Screen(name) => format!("screen:{name}"),
            Target::Window(handle) => format!("window:{handle}"),
        }
    }

    fn source_type(&self) -> u32 {
        match self {
            Target::Screen(_) => TYPE_SCREEN,
            Target::Window(_) => TYPE_WINDOW,
        }
    }
}

/// The choice `raw` is, or `None` when it is not one the launcher may print:
/// `screen:<name>` with a name on the screen list, or `window:<digits>` with a
/// handle on the window list, and no carriage return or line feed anywhere.
/// `types` is what the app asked for (a mask of the portal's source types);
/// 0 means unknown, which allows both kinds.
pub fn validate(raw: &str, lists: &Lists, types: u32) -> Option<Target> {
    if raw.len() > MAX_TARGET_LEN || raw.contains(['\r', '\n']) {
        return None;
    }
    let target = if let Some(name) = raw.strip_prefix("screen:") {
        if !lists.screens.iter().any(|screen| screen == name) {
            return None;
        }
        Target::Screen(name.to_string())
    } else {
        // Anything that is neither form is not a choice.
        let digits = raw.strip_prefix("window:")?;
        let handle = handle_number(digits)?;
        if !lists.windows.contains(&handle) {
            return None;
        }
        Target::Window(handle)
    };
    (types == 0 || types & target.source_type() != 0).then_some(target)
}

/// The line xdph reads. `flag_r` is the `r` flag: restore data, which the
/// relay needs for the same gesture. It goes out only once the relay has been
/// told, by a successful `Answer`, what the person chose for "remember": xdph
/// stores a restore token for the app id the frontend found whenever it sees
/// `r`, and the relay is what keeps that token from ever reaching the app.
pub fn selection_line(target: &Target, flag_r: bool) -> String {
    format!(
        "[SELECTION]{}/{}\n",
        if flag_r { "r" } else { "" },
        target.text()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Lists {
        Lists {
            screens: vec!["DP-2".to_string(), "weird:name;1".to_string()],
            windows: vec![42, 3_735_928_559],
        }
    }

    #[test]
    fn a_screen_or_a_window_on_the_lists_is_a_choice() {
        let lists = lists();
        assert_eq!(
            validate("screen:DP-2", &lists, 0),
            Some(Target::Screen("DP-2".to_string()))
        );
        assert_eq!(
            validate("screen:weird:name;1", &lists, 0),
            Some(Target::Screen("weird:name;1".to_string()))
        );
        assert_eq!(validate("window:42", &lists, 0), Some(Target::Window(42)));
        assert_eq!(
            validate("window:3735928559", &lists, 0),
            Some(Target::Window(3_735_928_559))
        );
    }

    #[test]
    fn a_target_off_the_lists_is_no_choice() {
        let lists = lists();
        for raw in [
            "screen:HDMI-9",
            "screen:dp-2",
            "screen:DP-2 ",
            "screen:",
            "window:43",
            "window:0",
            "window:",
            // Not decimal digits.
            "window:0x2a",
            "window:+42",
            "window:-42",
            "window: 42",
            "window:42 ",
            "window:4.2e1",
            "window:42abc",
            // More than 32 bits.
            "window:4294967338",
            "window:99999999999999999999",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn only_the_two_forms_are_accepted() {
        let lists = lists();
        for raw in [
            "",
            "DP-2",
            "42",
            "screens:DP-2",
            "Screen:DP-2",
            "window",
            "workspace:1",
            "workspace-id:1",
            "region:DP-2@0,0,10,10",
            "r/screen:DP-2",
            "/screen:DP-2",
            " screen:DP-2",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn no_line_break_gets_through_even_on_the_lists() {
        let mut lists = lists();
        lists
            .screens
            .push("DP-3\n[SELECTION]r/screen:DP-2".to_string());
        lists.screens.push("DP-4\r".to_string());
        for raw in [
            "screen:DP-2\n",
            "screen:DP-2\r\n",
            "screen:DP-2\nscreen:DP-3",
            "screen:DP-3\n[SELECTION]r/screen:DP-2",
            "screen:DP-4\r",
            "window:42\n",
            "window:42\r",
            "\nscreen:DP-2",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn a_target_that_is_too_long_is_no_choice() {
        let mut lists = lists();
        let long = "n".repeat(MAX_TARGET_LEN);
        lists.screens.push(long.clone());
        assert_eq!(validate(&format!("screen:{long}"), &lists, 0), None);
    }

    #[test]
    fn a_kind_the_app_did_not_ask_for_is_no_choice() {
        let lists = lists();
        // A window for an app that asked for a monitor, and the reverse.
        assert_eq!(validate("window:42", &lists, TYPE_SCREEN), None);
        assert_eq!(validate("screen:DP-2", &lists, TYPE_WINDOW), None);
        assert!(validate("screen:DP-2", &lists, TYPE_SCREEN).is_some());
        assert!(validate("window:42", &lists, TYPE_WINDOW).is_some());
        // Both asked, or the relay did not say (0): both are fine.
        for types in [TYPE_SCREEN | TYPE_WINDOW, TYPE_SCREEN | TYPE_WINDOW | 4, 0] {
            assert!(validate("screen:DP-2", &lists, types).is_some(), "{types}");
            assert!(validate("window:42", &lists, types).is_some(), "{types}");
        }
        // Only a virtual monitor asked for: this picker offers neither.
        assert_eq!(validate("screen:DP-2", &lists, 4), None);
        assert_eq!(validate("window:42", &lists, 4), None);
    }

    #[test]
    fn the_line_has_the_flag_only_when_asked_to() {
        let screen = Target::Screen("DP-2".to_string());
        assert_eq!(selection_line(&screen, true), "[SELECTION]r/screen:DP-2\n");
        assert_eq!(selection_line(&screen, false), "[SELECTION]/screen:DP-2\n");
        let window = Target::Window(42);
        assert_eq!(selection_line(&window, true), "[SELECTION]r/window:42\n");
        assert_eq!(selection_line(&window, false), "[SELECTION]/window:42\n");
        // One line, and the handle is written in plain decimal whatever the
        // shell sent.
        let lists = Lists {
            screens: vec![],
            windows: vec![42],
        };
        let padded = validate("window:0042", &lists, 0).unwrap();
        assert_eq!(selection_line(&padded, false), "[SELECTION]/window:42\n");
        for line in [
            selection_line(&screen, true),
            selection_line(&window, false),
        ] {
            assert_eq!(line.matches('\n').count(), 1);
            assert!(line.ends_with('\n'));
        }
    }
}
