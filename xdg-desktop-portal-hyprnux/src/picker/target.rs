//! What the launcher accepts as a choice, and the line it prints for it.
//!
//! xdph reads the first line of the picker's standard output after
//! `[SELECTION]`: `<flags>/<target>`. The only flag is `r`, which asks xdph
//! for restore data. The targets are `screen:<name>`, `window:<handle>`,
//! `region:<screen>@<x>,<y>,<width>,<height>` and `workspace-id:<id>`.
//!
//! The shell answers with `screen:<name>`, `window:<handle>`, `region:` as
//! above, or `workspace:<id>` (the id it was sent in the request; xdph's own
//! spelling `workspace-id:<id>` is read the same). The launcher accepts an
//! answer only if
//!
//! - it names something on the lists xdph gave: a screen by name, a window by
//!   handle, a workspace by id, a region of a screen whose size is known and
//!   that lies wholly inside it;
//! - it is of a kind the app asked for, when the relay says what that was (see
//!   [`validate`]);
//! - every number in it is plain decimal digits, and every region side is at
//!   least 1 and at most what xdph itself accepts;
//! - it has no line break in it.
//!
//! What is printed is never the shell's text: it is built again from the
//! values that were read, so what xdph parses is exactly what was checked.
//! Anything else is no choice at all: nothing is printed.

use crate::lists::{handle_number, Lists};

/// The portal's source types, as the relay and the app say them.
pub const TYPE_SCREEN: u32 = 1;
pub const TYPE_WINDOW: u32 = 2;
pub const TYPE_VIRTUAL: u32 = 4;

/// The mask of source types an app asked for, as the launcher reads what the
/// relay says. The relay gives 0 for a question whose `types` is not a usable
/// mask; the portal's rule for an app that does not say is the default, the
/// screen, and never "anything", so a 0 reads as [`TYPE_SCREEN`]. Any other
/// mask is as the relay gave it. This is for a request the relay answered
/// for: with no relay the launcher does not know what was asked, and
/// [`validate`] is then given 0, which allows every kind.
pub fn asked_types(from_the_relay: u32) -> u32 {
    if from_the_relay == 0 {
        TYPE_SCREEN
    } else {
        from_the_relay
    }
}

/// A target longer than this is not one xdph's lists could produce.
const MAX_TARGET_LEN: usize = 4096;

/// The biggest side or position xdph reads in a region (it refuses a width or
/// a height above a signed 32-bit integer).
const MAX_COORDINATE: u32 = i32::MAX as u32;

/// A choice that stood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Screen(String),
    Window(u32),
    /// A rectangle of a screen, in the logical pixels of the screen list.
    Region {
        screen: String,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// A workspace, by the id xdph gave it for this request.
    Workspace(u64),
}

impl Target {
    /// The target as xdph reads it.
    pub fn text(&self) -> String {
        match self {
            Target::Screen(name) => format!("screen:{name}"),
            Target::Window(handle) => format!("window:{handle}"),
            Target::Region {
                screen,
                x,
                y,
                width,
                height,
            } => format!("region:{screen}@{x},{y},{width},{height}"),
            Target::Workspace(id) => format!("workspace-id:{id}"),
        }
    }

    /// Whether an app that asked for `types` (a mask of the portal's source
    /// types, 0 when the launcher does not know) may be given this. xdph
    /// announces a region and a workspace as a virtual source, but they are
    /// screen content, which an app that asked for monitors may be given too:
    /// either of those two bits is enough. An app that asked for windows only
    /// gets neither.
    fn is_wanted_by(&self, types: u32) -> bool {
        let wanted = match self {
            Target::Screen(_) => TYPE_SCREEN,
            Target::Window(_) => TYPE_WINDOW,
            Target::Region { .. } | Target::Workspace(_) => TYPE_SCREEN | TYPE_VIRTUAL,
        };
        types == 0 || types & wanted != 0
    }
}

/// A number as xdph writes one: ASCII digits only, no sign, no blank, no zero
/// in front of another digit.
fn plain_number(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

/// A region side or position: a plain number xdph accepts.
fn coordinate(text: &str) -> Option<u32> {
    u32::try_from(plain_number(text)?)
        .ok()
        .filter(|value| *value <= MAX_COORDINATE)
}

/// The region `rest` (what follows `region:`) names: a screen of the list,
/// `@`, then four numbers. xdph cuts at the FIRST `@`, so a screen name that
/// holds one cannot be the part before it and is never found.
fn region(rest: &str, lists: &Lists) -> Option<Target> {
    let (screen, numbers) = rest.split_once('@')?;
    let size = lists.screen(screen)?.geometry?;
    let mut parts = numbers.split(',');
    let x = coordinate(parts.next()?)?;
    let y = coordinate(parts.next()?)?;
    let width = coordinate(parts.next()?)?;
    let height = coordinate(parts.next()?)?;
    if parts.next().is_some() || width == 0 || height == 0 {
        return None;
    }
    // Wholly inside the screen: the far edges may touch its own.
    if x.checked_add(width)? > size.width || y.checked_add(height)? > size.height {
        return None;
    }
    Some(Target::Region {
        screen: screen.to_string(),
        x,
        y,
        width,
        height,
    })
}

/// The workspace `digits` names, when its id is on the list. Id 0 is never
/// one (xdph refuses it).
fn workspace(digits: &str, lists: &Lists) -> Option<Target> {
    let id = plain_number(digits)?;
    (id != 0 && lists.workspaces.iter().any(|w| w.id == id)).then_some(Target::Workspace(id))
}

/// The choice `raw` is, or `None` when it is not one the launcher may print:
/// `screen:<name>` with a name on the screen list, `window:<digits>` with a
/// handle on the window list, `region:<screen>@<x>,<y>,<width>,<height>`
/// inside a screen of the list, or `workspace:<id>` with an id on the
/// workspace list, and no carriage return or line feed anywhere.
///
/// `types` is what the app asked for (a mask of the portal's source types).
/// The flow gives 0 only when no relay said what was asked: the launcher then
/// does not know, and allows every kind, as xdph's own picker does. When the
/// relay answered, the mask is [`asked_types`] of what it said, never 0. A
/// region or a workspace is allowed when the app asked for monitors or for
/// virtual sources, and never when it asked only for windows.
pub fn validate(raw: &str, lists: &Lists, types: u32) -> Option<Target> {
    if raw.len() > MAX_TARGET_LEN || raw.contains(['\r', '\n']) {
        return None;
    }
    let target = if let Some(name) = raw.strip_prefix("screen:") {
        lists.screen(name)?;
        Target::Screen(name.to_string())
    } else if let Some(digits) = raw.strip_prefix("window:") {
        let handle = handle_number(digits)?;
        if !lists.windows.contains(&handle) {
            return None;
        }
        Target::Window(handle)
    } else if let Some(rest) = raw.strip_prefix("region:") {
        region(rest, lists)?
    } else {
        // Anything that is none of the forms is not a choice.
        let digits = raw
            .strip_prefix("workspace:")
            .or_else(|| raw.strip_prefix("workspace-id:"))?;
        workspace(digits, lists)?
    };
    target.is_wanted_by(types).then_some(target)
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
    use crate::lists::{Geometry, Screen, Workspace, MAX_WORKSPACE_ID};

    fn screen(name: &str, x: i32, y: i32, width: u32, height: u32) -> Screen {
        Screen {
            name: name.to_string(),
            geometry: Some(Geometry {
                x,
                y,
                width,
                height,
            }),
        }
    }

    fn lists() -> Lists {
        Lists {
            screens: vec![
                screen("DP-2", 0, 0, 2560, 1440),
                screen("weird:name;1", 2560, 0, 1920, 1080),
                // Left of the origin, and one whose size did not read.
                screen("DP-1", -1920, 0, 1920, 1080),
                Screen {
                    name: "HDMI-A-2".to_string(),
                    geometry: None,
                },
                screen("at@sign", 0, 0, 100, 100),
            ],
            windows: vec![42, 3_735_928_559],
            workspaces: vec![
                Workspace {
                    id: 1,
                    name: "1".to_string(),
                    outputs: vec!["DP-2".to_string()],
                },
                Workspace {
                    id: 23,
                    name: "web".to_string(),
                    outputs: Vec::new(),
                },
            ],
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
    fn a_region_inside_a_screen_is_a_choice() {
        let lists = lists();
        let region = |screen: &str, x, y, width, height| {
            Some(Target::Region {
                screen: screen.to_string(),
                x,
                y,
                width,
                height,
            })
        };
        assert_eq!(
            validate("region:DP-2@10,20,300,200", &lists, 0),
            region("DP-2", 10, 20, 300, 200)
        );
        // The whole screen, and the corner pixel: the far edges may touch.
        assert_eq!(
            validate("region:DP-2@0,0,2560,1440", &lists, 0),
            region("DP-2", 0, 0, 2560, 1440)
        );
        assert_eq!(
            validate("region:DP-2@2559,1439,1,1", &lists, 0),
            region("DP-2", 2559, 1439, 1, 1)
        );
        // Positions are on the screen, not on the layout: a screen left of
        // the origin takes them from its own corner.
        assert_eq!(
            validate("region:DP-1@100,100,50,50", &lists, 0),
            region("DP-1", 100, 100, 50, 50)
        );
        // A name with a colon or a semicolon in it.
        assert_eq!(
            validate("region:weird:name;1@0,0,5,5", &lists, 0),
            region("weird:name;1", 0, 0, 5, 5)
        );
    }

    #[test]
    fn a_region_that_is_not_wholly_inside_a_screen_of_the_list_is_no_choice() {
        let lists = lists();
        for raw in [
            // Past an edge, by one.
            "region:DP-2@1,0,2560,1440",
            "region:DP-2@0,1,2560,1440",
            "region:DP-2@0,0,2561,1440",
            "region:DP-2@0,0,2560,1441",
            "region:DP-2@2560,0,1,1",
            "region:DP-2@0,1440,1,1",
            // The sum would overflow: it must not wrap into the screen.
            "region:DP-2@4294967295,0,2,1",
            "region:DP-2@4294967295,0,1,1",
            "region:DP-2@2147483647,0,2147483647,1",
            "region:DP-2@0,2147483647,1,2147483647",
            // Beyond what xdph reads.
            "region:DP-2@0,0,2147483648,1",
            "region:DP-2@0,0,1,2147483648",
            "region:DP-2@2147483648,0,1,1",
            "region:DP-2@0,0,4294967296,1",
            "region:DP-2@0,0,99999999999999999999999,1",
            // Nothing in it.
            "region:DP-2@0,0,0,10",
            "region:DP-2@0,0,10,0",
            "region:DP-2@0,0,0,0",
            // A screen that is not on the list, or whose size is not known.
            "region:DP-9@0,0,10,10",
            "region:dp-2@0,0,10,10",
            "region:HDMI-A-2@0,0,10,10",
            "region:@0,0,10,10",
            // Cut at the first @: a name with one in it is never found.
            "region:at@sign@0,0,10,10",
            "region:at@0,0,10,10",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn a_region_that_is_not_four_plain_numbers_is_no_choice() {
        let lists = lists();
        for raw in [
            "region:DP-2",
            "region:DP-2@",
            "region:DP-2@0,0,10",
            "region:DP-2@0,0,10,10,10",
            "region:DP-2@0,0,10,10,",
            "region:DP-2@,0,10,10",
            "region:DP-2@0,,10,10",
            "region:DP-2@0,0,10,",
            "region:DP-2@0;0;10;10",
            "region:DP-2@0 0 10 10",
            "region:DP-2@0, 0,10,10",
            "region:DP-2@0,0 ,10,10",
            "region:DP-2@ 0,0,10,10",
            "region:DP-2@0,0,10,10 ",
            "region:DP-2@0,0,10,10@",
            "region:DP-2@0,0,10,10@1,1,1,1",
            // Not decimal, signed, or with a stray zero in front.
            "region:DP-2@-1,0,10,10",
            "region:DP-2@0,-0,10,10",
            "region:DP-2@+1,0,10,10",
            "region:DP-2@0x1,0,10,10",
            "region:DP-2@1.5,0,10,10",
            "region:DP-2@1e1,0,10,10",
            "region:DP-2@a,0,10,10",
            "region:DP-2@00,0,10,10",
            "region:DP-2@01,0,10,10",
            "region:DP-2@0,0,010,10",
            "region:DP-2@0,0,10,0010",
            "region:DP-2@\u{663},0,10,10",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn a_workspace_on_the_list_is_a_choice_in_either_spelling() {
        let lists = lists();
        for raw in ["workspace:1", "workspace-id:1"] {
            assert_eq!(
                validate(raw, &lists, 0),
                Some(Target::Workspace(1)),
                "{raw}"
            );
        }
        assert_eq!(
            validate("workspace:23", &lists, 0),
            Some(Target::Workspace(23))
        );
    }

    #[test]
    fn a_workspace_that_is_not_on_the_list_is_no_choice() {
        let lists = lists();
        for raw in [
            "workspace:2",
            "workspace:0",
            "workspace:",
            "workspace-id:",
            "workspace-id:0",
            "workspace-id:24",
            // The name is not the id.
            "workspace:web",
            "workspace:name",
            // Not plain decimal digits.
            "workspace:+1",
            "workspace:-1",
            "workspace: 1",
            "workspace:1 ",
            "workspace:01",
            "workspace:001",
            "workspace:0x1",
            "workspace:1.0",
            "workspace:1e0",
            "workspace:1,2",
            "workspace:18446744073709551617",
            "workspace:99999999999999999999999999",
            "workspaces:1",
            "Workspace:1",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
        // No list at all is no workspace.
        let none = Lists {
            workspaces: Vec::new(),
            ..lists
        };
        assert_eq!(validate("workspace:1", &none, 0), None);
        assert_eq!(validate("workspace-id:1", &none, 0), None);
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
    fn only_the_four_forms_are_accepted() {
        let lists = lists();
        for raw in [
            "",
            "DP-2",
            "42",
            "screens:DP-2",
            "Screen:DP-2",
            "window",
            "workspace",
            "regions:DP-2@0,0,10,10",
            "Region:DP-2@0,0,10,10",
            "region",
            "r/screen:DP-2",
            "/screen:DP-2",
            " screen:DP-2",
            " region:DP-2@0,0,10,10",
            " workspace:1",
            "r/region:DP-2@0,0,10,10",
            "r/workspace-id:1",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn no_line_break_gets_through_even_on_the_lists() {
        let mut lists = lists();
        lists
            .screens
            .push(screen("DP-3\n[SELECTION]r/screen:DP-2", 0, 0, 100, 100));
        lists.screens.push(screen("DP-4\r", 0, 0, 100, 100));
        for raw in [
            "screen:DP-2\n",
            "screen:DP-2\r\n",
            "screen:DP-2\nscreen:DP-3",
            "screen:DP-3\n[SELECTION]r/screen:DP-2",
            "screen:DP-4\r",
            "window:42\n",
            "window:42\r",
            "\nscreen:DP-2",
            "region:DP-3\n[SELECTION]r/screen:DP-2@0,0,1,1",
            "region:DP-4\r@0,0,1,1",
            "region:DP-2@0,0,10,10\n",
            "region:DP-2@0,0,10,10\r",
            "region:DP-2@0,0,10,\n10",
            "workspace:1\n",
            "workspace:1\r",
            "workspace-id:1\n[SELECTION]r/screen:DP-2",
        ] {
            assert_eq!(validate(raw, &lists, 0), None, "{raw:?}");
        }
    }

    #[test]
    fn a_target_that_is_too_long_is_no_choice() {
        let mut lists = lists();
        let long = "n".repeat(MAX_TARGET_LEN);
        lists.screens.push(screen(&long, 0, 0, 100, 100));
        assert_eq!(validate(&format!("screen:{long}"), &lists, 0), None);
        assert_eq!(validate(&format!("region:{long}@0,0,1,1"), &lists, 0), None);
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
        for types in [
            TYPE_SCREEN | TYPE_WINDOW,
            TYPE_SCREEN | TYPE_WINDOW | TYPE_VIRTUAL,
            0,
        ] {
            assert!(validate("screen:DP-2", &lists, types).is_some(), "{types}");
            assert!(validate("window:42", &lists, types).is_some(), "{types}");
        }
        // Only a virtual monitor asked for: neither a screen nor a window.
        assert_eq!(validate("screen:DP-2", &lists, TYPE_VIRTUAL), None);
        assert_eq!(validate("window:42", &lists, TYPE_VIRTUAL), None);
    }

    #[test]
    fn a_region_or_a_workspace_needs_the_monitor_or_the_virtual_type_asked_for() {
        let lists = lists();
        let region = "region:DP-2@0,0,10,10";
        let workspace = "workspace:1";
        // Monitors, virtual sources, either, everything, or unknown.
        for types in [
            TYPE_SCREEN,
            TYPE_VIRTUAL,
            TYPE_SCREEN | TYPE_VIRTUAL,
            TYPE_SCREEN | TYPE_WINDOW,
            TYPE_WINDOW | TYPE_VIRTUAL,
            TYPE_SCREEN | TYPE_WINDOW | TYPE_VIRTUAL,
            0,
        ] {
            assert!(validate(region, &lists, types).is_some(), "{types}");
            assert!(validate(workspace, &lists, types).is_some(), "{types}");
        }
        // Windows only: neither, whatever is on the lists.
        assert_eq!(validate(region, &lists, TYPE_WINDOW), None);
        assert_eq!(validate(workspace, &lists, TYPE_WINDOW), None);
        // And a mask of bits the portal does not know has none of them.
        assert_eq!(validate(region, &lists, 8), None);
        assert_eq!(validate(workspace, &lists, 8), None);
    }

    #[test]
    fn what_each_mask_the_relay_can_give_allows_and_a_zero_reads_as_monitors() {
        let lists = lists();
        let kinds = [
            "screen:DP-2",
            "window:42",
            "region:DP-2@0,0,10,10",
            "workspace:1",
        ];
        // The mask the relay gives, then whether a screen, a window, a region
        // and a workspace may be chosen.
        for (from_the_relay, allowed) in [
            (0, [true, false, true, true]),
            (TYPE_SCREEN, [true, false, true, true]),
            (TYPE_WINDOW, [false, true, false, false]),
            (TYPE_SCREEN | TYPE_WINDOW, [true, true, true, true]),
            (TYPE_VIRTUAL, [false, false, true, true]),
            (TYPE_SCREEN | TYPE_VIRTUAL, [true, false, true, true]),
            (TYPE_WINDOW | TYPE_VIRTUAL, [false, true, true, true]),
            (7, [true, true, true, true]),
        ] {
            let types = asked_types(from_the_relay);
            assert_ne!(types, 0, "{from_the_relay}");
            for (kind, allowed) in kinds.into_iter().zip(allowed) {
                assert_eq!(
                    validate(kind, &lists, types).is_some(),
                    allowed,
                    "{from_the_relay} {kind}"
                );
            }
        }
        assert_eq!(asked_types(0), TYPE_SCREEN);
        assert_eq!(asked_types(6), 6);
        // With no relay there is no mask to read: the launcher gives 0 and
        // every kind is allowed.
        for kind in kinds {
            assert!(validate(kind, &lists, 0).is_some(), "{kind}");
        }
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
            workspaces: vec![],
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

    #[test]
    fn a_region_and_a_workspace_are_printed_in_xdphs_own_form() {
        let lists = lists();
        let region = validate("region:DP-2@10,20,300,200", &lists, 0).unwrap();
        assert_eq!(
            selection_line(&region, true),
            "[SELECTION]r/region:DP-2@10,20,300,200\n"
        );
        assert_eq!(
            selection_line(&region, false),
            "[SELECTION]/region:DP-2@10,20,300,200\n"
        );
        // Whichever way the shell spelled the workspace, xdph is told with
        // its own word.
        for raw in ["workspace:23", "workspace-id:23"] {
            let workspace = validate(raw, &lists, 0).unwrap();
            assert_eq!(
                selection_line(&workspace, true),
                "[SELECTION]r/workspace-id:23\n"
            );
            assert_eq!(
                selection_line(&workspace, false),
                "[SELECTION]/workspace-id:23\n"
            );
        }
    }

    #[test]
    fn every_id_a_list_can_hold_is_an_id_the_answer_can_name() {
        let mut lists = lists();
        let ids = [1u64, 23, 1 << 40, MAX_WORKSPACE_ID];
        lists.workspaces = ids
            .iter()
            .map(|id| Workspace {
                id: *id,
                name: id.to_string(),
                outputs: Vec::new(),
            })
            .collect();
        for id in ids {
            assert_eq!(
                validate(&format!("workspace:{id}"), &lists, 0),
                Some(Target::Workspace(id))
            );
        }
    }
}
