//! The lists xdph hands a picker in its environment, read only as far as the
//! launcher needs: the screens (with their size), the handles of the windows
//! and the workspaces (with the id that names them for this request only) it
//! may answer with. The shell parses the raw screen and window lists for its
//! own purposes (titles, thumbnails); the launcher forwards them untouched,
//! adds the screens and the workspaces in a parsed form, and keeps these sets
//! to check the shell's answer against.
//!
//! Formats, as xdph writes them (proven on its sources, see
//! `docs/screencast-relay.md`):
//!
//! - `XDPH_OUTPUT_SHARING_LIST`: per screen
//!   `{length of the name}:{name}:{x}:{y}:{width}:{height};`, the geometry in
//!   logical pixels. The length comes first because a name may hold a colon or
//!   a semicolon. `x` and `y` may be negative; xdph leaves out a screen
//!   without a name or without a positive size.
//! - `XDPH_WINDOW_SHARING_LIST`: per window
//!   `{handle}[HC>]{class}[HT>]{title}[HE>]{mapping}[HA>]`, the handle written
//!   in decimal. A class or a title never holds `[HA>]` (xdph turns a `]` that
//!   follows a `>` into a blank).
//! - `XDPH_WORKSPACE_SHARING_LIST_V3`: per workspace
//!   `{id}[HN>]{length of the name}:{name}[HM>]{number of screens}:` then per
//!   screen `{length}:{name}`, then `[HE>]`. The id is a counter of xdph's own,
//!   good for this request only. The variable is optional: an xdph without
//!   it, or without a workspace to offer, gives no workspace.
//!
//! All the readers are as generous as the shell's: whatever the shell can show
//! as a choice is a name, a handle or an id here, so a valid choice is never
//! refused for a detail of the list. Only what a region needs to be checked
//! (the size of its screen) is exact: a screen whose geometry does not read
//! can be chosen as a screen and takes no region.

pub const OUTPUT_LIST_ENV: &str = "XDPH_OUTPUT_SHARING_LIST";
pub const WINDOW_LIST_ENV: &str = "XDPH_WINDOW_SHARING_LIST";
pub const WORKSPACE_LIST_ENV: &str = "XDPH_WORKSPACE_SHARING_LIST_V3";

const WINDOW_END: &str = "[HA>]";
const CLASS_START: &str = "[HC>]";
const WORKSPACE_NAME: &[u8] = b"[HN>]";
const WORKSPACE_SCREENS: &[u8] = b"[HM>]";
const WORKSPACE_END: &[u8] = b"[HE>]";

/// The largest workspace id taken in: the biggest integer a JSON reader on the
/// shell's side keeps exactly. A counter never gets near it.
pub const MAX_WORKSPACE_ID: u64 = (1 << 53) - 1;

/// The rectangle of a screen, in the logical pixels xdph uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A screen of the list: its name and, when the list gave a geometry that
/// reads, its rectangle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub geometry: Option<Geometry>,
}

/// A workspace of the list. `id` names it for this request only and is never
/// kept; `name` is what a preference can hold; `outputs` are the screens it is
/// shown on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: u64,
    pub name: String,
    pub outputs: Vec<String>,
}

/// What a choice may name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub screens: Vec<Screen>,
    pub windows: Vec<u32>,
    pub workspaces: Vec<Workspace>,
}

impl Lists {
    pub fn parse(outputs: &str, windows: &str, workspaces: &str) -> Self {
        Self {
            screens: output_screens(outputs),
            windows: window_handles(windows),
            workspaces: workspace_list(workspaces),
        }
    }

    /// The screen called `name`.
    pub fn screen(&self, name: &str) -> Option<&Screen> {
        self.screens.iter().find(|screen| screen.name == name)
    }
}

/// The index of the first `wanted` at or after `from`.
fn position(bytes: &[u8], wanted: u8, from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .iter()
        .position(|b| *b == wanted)
        .map(|at| from + at)
}

/// The index of the first `needle` at or after `from`.
fn find(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| from + at)
}

/// A non-empty run of ASCII digits (no sign, no blank) as a number.
fn digits(text: &[u8]) -> Option<usize> {
    if text.is_empty() || text.len() > 9 || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// `{length}:{text}` read from `at`: the text, as bytes, and where it ends.
/// The text may be empty.
fn sized(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let colon = position(bytes, b':', at)?;
    let length = digits(&bytes[at..colon])?;
    let start = colon + 1;
    let end = start
        .checked_add(length)
        .filter(|end| *end <= bytes.len())?;
    Some((&bytes[start..end], end))
}

/// A whole-number text: ASCII digits and, when `signed`, one leading minus.
fn whole(text: &str, signed: bool) -> Option<i64> {
    let body = match text.strip_prefix('-') {
        Some(rest) if signed => rest,
        _ => text,
    };
    if body.is_empty() || body.len() > 10 || !body.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The geometry of a screen entry: what stands after the name, `:x:y:w:h`.
fn geometry(rest: &[u8]) -> Option<Geometry> {
    let text = std::str::from_utf8(rest.strip_prefix(b":")?).ok()?;
    let mut parts = text.split(':');
    let x = i32::try_from(whole(parts.next()?, true)?).ok()?;
    let y = i32::try_from(whole(parts.next()?, true)?).ok()?;
    let width = u32::try_from(whole(parts.next()?, false)?).ok()?;
    let height = u32::try_from(whole(parts.next()?, false)?).ok()?;
    if parts.next().is_some() || width == 0 || height == 0 {
        return None;
    }
    Some(Geometry {
        x,
        y,
        width,
        height,
    })
}

/// The screens of an `XDPH_OUTPUT_SHARING_LIST`, in order. A list that stops
/// making sense (a length that is not a number, or that runs past the end)
/// ends there; an entry whose name is not text, or that has no geometry after
/// it, is skipped; an entry whose geometry does not read is a screen without
/// one.
pub fn output_screens(raw: &str) -> Vec<Screen> {
    let bytes = raw.as_bytes();
    let mut screens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some(colon) = position(bytes, b':', at) else {
            break;
        };
        let Some(length) = digits(&bytes[at..colon]).filter(|length| *length > 0) else {
            break;
        };
        let start = colon + 1;
        let Some(end_of_name) = start.checked_add(length).filter(|end| *end <= bytes.len()) else {
            break;
        };
        let Some(end) = position(bytes, b';', end_of_name) else {
            break;
        };
        let rest = &bytes[end_of_name..end];
        at = end + 1;
        if rest.first() != Some(&b':') {
            continue;
        }
        if let Ok(name) = std::str::from_utf8(&bytes[start..end_of_name]) {
            screens.push(Screen {
                name: name.to_string(),
                geometry: geometry(rest),
            });
        }
    }
    screens
}

/// A handle as xdph writes it: decimal digits, 32 bits.
pub fn handle_number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The handles of the windows of an `XDPH_WINDOW_SHARING_LIST`, in order, each
/// once. An entry that has no readable handle is skipped.
pub fn window_handles(raw: &str) -> Vec<u32> {
    let mut handles = Vec::new();
    for entry in raw.split(WINDOW_END) {
        let Some((handle, _)) = entry.split_once(CLASS_START) else {
            continue;
        };
        let Some(handle) = handle_number(handle.trim()) else {
            continue;
        };
        if !handles.contains(&handle) {
            handles.push(handle);
        }
    }
    handles
}

/// A workspace id as xdph writes it: decimal digits, 64 bits.
pub fn workspace_id(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// One entry of the workspace list read from `at`, and where it ends. `None`
/// when the list stops making sense here: a marker or a length that is not
/// where it should be, or a text that a length cut in the middle of a
/// character.
fn workspace_entry(bytes: &[u8], at: usize) -> Option<(Workspace, usize)> {
    let name_mark = find(bytes, WORKSPACE_NAME, at)?;
    let id = workspace_id(std::str::from_utf8(&bytes[at..name_mark]).ok()?)?;
    let (name, at) = sized(bytes, name_mark + WORKSPACE_NAME.len())?;
    let at = bytes
        .get(at..)?
        .starts_with(WORKSPACE_SCREENS)
        .then_some(at + WORKSPACE_SCREENS.len())?;
    let colon = position(bytes, b':', at)?;
    let count = digits(&bytes[at..colon])?;
    let mut at = colon + 1;
    let mut outputs = Vec::new();
    for _ in 0..count {
        let (output, next) = sized(bytes, at)?;
        at = next;
        outputs.push(std::str::from_utf8(output).ok()?.to_string());
    }
    let end = bytes
        .get(at..)?
        .starts_with(WORKSPACE_END)
        .then_some(at + WORKSPACE_END.len())?;
    let workspace = Workspace {
        id,
        name: std::str::from_utf8(name).ok()?.to_string(),
        outputs,
    };
    Some((workspace, end))
}

/// The workspaces of an `XDPH_WORKSPACE_SHARING_LIST_V3`, in order, each id
/// once. A list that stops making sense ends there; an entry whose id is 0 or
/// beyond [`MAX_WORKSPACE_ID`], or that repeats an id, is skipped. An empty
/// list is no workspace.
pub fn workspace_list(raw: &str) -> Vec<Workspace> {
    let bytes = raw.as_bytes();
    let mut list: Vec<Workspace> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some((workspace, end)) = workspace_entry(bytes, at) else {
            break;
        };
        at = end;
        if (1..=MAX_WORKSPACE_ID).contains(&workspace.id)
            && !list.iter().any(|known| known.id == workspace.id)
        {
            list.push(workspace);
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens, as xdph writes them.
    const OUTPUTS: &str = "4:DP-2:0:0:2560:1440;8:HDMI-A-1:2560:0:1920:1080;";
    /// Two windows, as xdph writes them (the last field is the mapping).
    const WINDOWS: &str = "3735928559[HC>]firefox[HT>]Mozilla Firefox[HE>]94123456789[HA>]42[HC>]kitty[HT>]~/src[HE>]0[HA>]";
    /// Three workspaces, as xdph writes them: on one screen, on two, on none.
    /// The screens of one workspace follow each other with no separator.
    const WORKSPACES: &str = "1[HN>]1:1[HM>]1:4:DP-2[HE>]\
                              7[HN>]3:web[HM>]2:4:DP-28:HDMI-A-1[HE>]\
                              9[HN>]5:\u{e9}t\u{e9}[HM>]0:[HE>]";

    fn names(raw: &str) -> Vec<String> {
        output_screens(raw)
            .into_iter()
            .map(|screen| screen.name)
            .collect()
    }

    #[test]
    fn the_screens_are_read_in_order_with_their_geometry() {
        assert_eq!(
            output_screens(OUTPUTS),
            vec![
                Screen {
                    name: "DP-2".to_string(),
                    geometry: Some(Geometry {
                        x: 0,
                        y: 0,
                        width: 2560,
                        height: 1440
                    })
                },
                Screen {
                    name: "HDMI-A-1".to_string(),
                    geometry: Some(Geometry {
                        x: 2560,
                        y: 0,
                        width: 1920,
                        height: 1080
                    })
                },
            ]
        );
        assert!(output_screens("").is_empty());
    }

    #[test]
    fn a_screen_left_of_the_origin_has_a_negative_position() {
        let screens = output_screens("4:DP-1:-1920:-200:1920:1080;");
        assert_eq!(
            screens[0].geometry,
            Some(Geometry {
                x: -1920,
                y: -200,
                width: 1920,
                height: 1080
            })
        );
    }

    #[test]
    fn a_geometry_that_does_not_read_leaves_a_screen_that_takes_no_region() {
        for list in [
            "4:DP-2:0:0;",
            "4:DP-2:0:0:10;",
            "4:DP-2:0:0:10:10:10;",
            "4:DP-2:a:0:10:10;",
            "4:DP-2:+1:0:10:10;",
            "4:DP-2:0:0:-10:10;",
            "4:DP-2:0:0:0:10;",
            "4:DP-2:0:0:10:0;",
            "4:DP-2:0:0:4294967296:10;",
            "4:DP-2:2147483648:0:10:10;",
            "4:DP-2:0: 0:10:10;",
            "4:DP-2::0:10:10;",
        ] {
            let screens = output_screens(&format!("{list}4:DP-3:0:0:5:5;"));
            // Still a screen, and the next one is still read.
            assert_eq!(screens.len(), 2, "{list}");
            assert_eq!(screens[0].name, "DP-2", "{list}");
            assert_eq!(screens[0].geometry, None, "{list}");
            assert!(screens[1].geometry.is_some(), "{list}");
        }
    }

    #[test]
    fn a_name_may_hold_a_colon_or_a_semicolon() {
        assert_eq!(
            names("5:a:b;c:0:0:10:10;4:DP-1:0:0:10:10;"),
            vec!["a:b;c", "DP-1"]
        );
        // Names are cut by their length, in bytes.
        assert_eq!(names("4:é-1:0:0:1:1;"), vec!["é-1"]);
    }

    #[test]
    fn a_list_that_stops_making_sense_ends_there() {
        // A length that runs past the end.
        assert_eq!(names("4:DP-2:0:0:1:1;99:short"), vec!["DP-2"]);
        // A length that is not a number, or zero, or signed.
        assert!(names("x:DP-2:0:0:1:1;").is_empty());
        assert!(names("0::0:0:1:1;").is_empty());
        assert!(names("-4:DP-2:0:0:1:1;").is_empty());
        assert!(names("+4:DP-2:0:0:1:1;").is_empty());
        assert!(names(" 4:DP-2:0:0:1:1;").is_empty());
        // No terminator.
        assert!(names("4:DP-2:0:0:1:1").is_empty());
        // Nothing after the name.
        assert!(names("4:DP-2;").is_empty());
        // A length that cuts a character in two does not give a name: the
        // entry is skipped, the next one is still read.
        assert_eq!(names("1:\u{e9}:0:0:1:1;4:DP-2:0:0:1:1;"), vec!["DP-2"]);
    }

    #[test]
    fn the_window_handles_are_read_in_decimal() {
        assert_eq!(window_handles(WINDOWS), vec![3_735_928_559, 42]);
        assert!(window_handles("").is_empty());
    }

    #[test]
    fn a_window_entry_without_a_readable_handle_is_skipped() {
        let list = "[HC>]a[HT>]b[HE>]0[HA>]0x2a[HC>]a[HT>]b[HE>]0[HA>]-3[HC>]a[HT>]b[HE>]0[HA>]\
                    99999999999[HC>]a[HT>]b[HE>]0[HA>]no separator[HA>]7[HC>]ok[HT>]ok[HE>]0[HA>]";
        assert_eq!(window_handles(list), vec![7]);
        // The same handle twice counts once.
        assert_eq!(
            window_handles("7[HC>]a[HT>]b[HE>]0[HA>]7[HC>]c[HT>]d[HE>]0[HA>]"),
            vec![7]
        );
        // The handle may be padded with blanks, as the shell trims it.
        assert_eq!(window_handles(" 8 [HC>]a[HT>]b[HE>]0[HA>]"), vec![8]);
    }

    #[test]
    fn the_workspaces_are_read_in_order_with_their_screens() {
        let list = workspace_list(WORKSPACES);
        assert_eq!(
            list,
            vec![
                Workspace {
                    id: 1,
                    name: "1".to_string(),
                    outputs: vec!["DP-2".to_string()]
                },
                Workspace {
                    id: 7,
                    name: "web".to_string(),
                    outputs: vec!["DP-2".to_string(), "HDMI-A-1".to_string()]
                },
                Workspace {
                    id: 9,
                    name: "\u{e9}t\u{e9}".to_string(),
                    outputs: Vec::new()
                },
            ]
        );
        assert!(workspace_list("").is_empty());
    }

    #[test]
    fn a_workspace_name_may_hold_the_markers_because_its_length_comes_first() {
        let name = "a[HE>]b[HN>]c:d";
        let list = workspace_list(&format!(
            "3[HN>]{}:{name}[HM>]1:{}:{name}[HE>]4[HN>]1:x[HM>]0:[HE>]",
            name.len(),
            name.len()
        ));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, 3);
        assert_eq!(list[0].name, name);
        assert_eq!(list[0].outputs, vec![name.to_string()]);
        assert_eq!(list[1].id, 4);
    }

    #[test]
    fn a_workspace_list_that_stops_making_sense_ends_there() {
        let good = "1[HN>]1:a[HM>]0:[HE>]";
        for broken in [
            // No marker, a length that is not a number or runs past the end.
            "2[HN>]x:b[HM>]0:[HE>]",
            "2[HN>]99:b[HM>]0:[HE>]",
            "2[HN>]1:b[HM>]x:[HE>]",
            "2[HN>]1:b[HM>]1:9:ab[HE>]",
            // A missing or misplaced marker.
            "2[HN>]1:b[HE>]",
            "2[HN>]1:b[HM>]0:",
            "2[HN>]1:b[HM>]1:1:c",
            "2 1:b[HM>]0:[HE>]",
            // An id that is not decimal digits.
            "x[HN>]1:b[HM>]0:[HE>]",
            "-2[HN>]1:b[HM>]0:[HE>]",
            "+2[HN>]1:b[HM>]0:[HE>]",
            " 2[HN>]1:b[HM>]0:[HE>]",
            "0x2[HN>]1:b[HM>]0:[HE>]",
            "[HN>]1:b[HM>]0:[HE>]",
            "garbage",
        ] {
            let list = workspace_list(&format!("{good}{broken}5[HN>]1:c[HM>]0:[HE>]"));
            assert_eq!(
                list.iter().map(|w| w.id).collect::<Vec<_>>(),
                vec![1],
                "{broken:?}"
            );
        }
    }

    #[test]
    fn a_workspace_that_cannot_be_offered_is_skipped_and_the_list_goes_on() {
        let list = workspace_list(&format!(
            "0[HN>]1:z[HM>]0:[HE>]\
             {}[HN>]3:big[HM>]0:[HE>]\
             {}[HN>]2:ok[HM>]0:[HE>]\
             5[HN>]1:a[HM>]0:[HE>]5[HN>]1:b[HM>]0:[HE>]",
            MAX_WORKSPACE_ID + 1,
            MAX_WORKSPACE_ID,
        ));
        let ids: Vec<u64> = list.iter().map(|w| w.id).collect();
        // 0 and too big are out, the repeated id counts once (the first).
        assert_eq!(ids, vec![MAX_WORKSPACE_ID, 5]);
        assert_eq!(list[1].name, "a");
        // A name cut in the middle of a character is a list that does not
        // make sense: it ends there.
        let cut =
            workspace_list("1[HN>]1:a[HM>]0:[HE>]2[HN>]1:\u{e9}[HM>]0:[HE>]3[HN>]1:c[HM>]0:[HE>]");
        assert_eq!(cut.iter().map(|w| w.id).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn an_absurd_number_of_screens_costs_nothing() {
        // The count is only believed as far as the data goes.
        assert!(workspace_list("1[HN>]1:a[HM>]999999999:[HE>]").is_empty());
    }

    #[test]
    fn the_lists_come_together() {
        let lists = Lists::parse(OUTPUTS, WINDOWS, WORKSPACES);
        assert_eq!(
            lists
                .screens
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["DP-2", "HDMI-A-1"]
        );
        assert_eq!(lists.windows, vec![3_735_928_559, 42]);
        assert_eq!(lists.workspaces.len(), 3);
        assert_eq!(lists.screen("HDMI-A-1").unwrap().geometry.unwrap().x, 2560);
        assert!(lists.screen("DP-9").is_none());
        assert_eq!(Lists::parse("", "", ""), Lists::default());
        // No workspace variable is no workspace.
        assert!(Lists::parse(OUTPUTS, WINDOWS, "").workspaces.is_empty());
    }
}
