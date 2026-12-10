//! The two lists xdph hands a picker in its environment, read only as far as
//! the launcher needs: the names of the screens and the handles of the
//! windows it may answer with. The shell parses the same raw lists for its own
//! purposes (titles, sizes, thumbnails); the launcher forwards them untouched
//! and keeps these two sets to check the shell's answer against.
//!
//! Formats, as xdph writes them (proven on its sources, see
//! `docs/screencast-relay.md`):
//!
//! - `XDPH_OUTPUT_SHARING_LIST`: per screen
//!   `{length of the name}:{name}:{x}:{y}:{width}:{height};`. The length comes
//!   first because a name may hold a colon or a semicolon.
//! - `XDPH_WINDOW_SHARING_LIST`: per window
//!   `{handle}[HC>]{class}[HT>]{title}[HE>]{mapping}[HA>]`, the handle written
//!   in decimal. A class or a title never holds `[HA>]` (xdph turns a `]` that
//!   follows a `>` into a blank).
//!
//! Both readers are as generous as the shell's: whatever the shell can show
//! as a choice is a name or a handle here, so a valid choice is never refused
//! for a detail of the list.

pub const OUTPUT_LIST_ENV: &str = "XDPH_OUTPUT_SHARING_LIST";
pub const WINDOW_LIST_ENV: &str = "XDPH_WINDOW_SHARING_LIST";

const WINDOW_END: &str = "[HA>]";
const CLASS_START: &str = "[HC>]";

/// What a choice may name.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub screens: Vec<String>,
    pub windows: Vec<u32>,
}

impl Lists {
    pub fn parse(outputs: &str, windows: &str) -> Self {
        Self {
            screens: output_names(outputs),
            windows: window_handles(windows),
        }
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

/// A non-empty run of ASCII digits (no sign, no blank) as a number.
fn digits(text: &[u8]) -> Option<usize> {
    if text.is_empty() || text.len() > 9 || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// The names of the screens of an `XDPH_OUTPUT_SHARING_LIST`, in order. A
/// list that stops making sense (a length that is not a number, or that runs
/// past the end) ends there; an entry whose name is not text, or that has no
/// geometry after it, is skipped.
pub fn output_names(raw: &str) -> Vec<String> {
    let bytes = raw.as_bytes();
    let mut names = Vec::new();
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
        let geometry = &bytes[end_of_name..end];
        at = end + 1;
        if geometry.first() != Some(&b':') {
            continue;
        }
        if let Ok(name) = std::str::from_utf8(&bytes[start..end_of_name]) {
            names.push(name.to_string());
        }
    }
    names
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens, as xdph writes them.
    const OUTPUTS: &str = "4:DP-2:0:0:2560:1440;8:HDMI-A-1:2560:0:1920:1080;";
    /// Two windows, as xdph writes them (the last field is the mapping).
    const WINDOWS: &str = "3735928559[HC>]firefox[HT>]Mozilla Firefox[HE>]94123456789[HA>]42[HC>]kitty[HT>]~/src[HE>]0[HA>]";

    #[test]
    fn the_screens_are_read_in_order() {
        assert_eq!(output_names(OUTPUTS), vec!["DP-2", "HDMI-A-1"]);
        assert_eq!(output_names(""), Vec::<String>::new());
    }

    #[test]
    fn a_name_may_hold_a_colon_or_a_semicolon() {
        assert_eq!(
            output_names("5:a:b;c:0:0:10:10;4:DP-1:0:0:10:10;"),
            vec!["a:b;c", "DP-1"]
        );
        // Names are cut by their length, in bytes.
        assert_eq!(output_names("4:é-1:0:0:1:1;"), vec!["é-1"]);
    }

    #[test]
    fn a_list_that_stops_making_sense_ends_there() {
        // A length that runs past the end.
        assert_eq!(output_names("4:DP-2:0:0:1:1;99:short"), vec!["DP-2"]);
        // A length that is not a number, or zero, or signed.
        assert!(output_names("x:DP-2:0:0:1:1;").is_empty());
        assert!(output_names("0::0:0:1:1;").is_empty());
        assert!(output_names("-4:DP-2:0:0:1:1;").is_empty());
        assert!(output_names("+4:DP-2:0:0:1:1;").is_empty());
        assert!(output_names(" 4:DP-2:0:0:1:1;").is_empty());
        // No terminator.
        assert!(output_names("4:DP-2:0:0:1:1").is_empty());
        // Nothing after the name.
        assert!(output_names("4:DP-2;").is_empty());
        // A length that cuts a character in two does not give a name: the
        // entry is skipped, the next one is still read.
        assert_eq!(
            output_names("1:\u{e9}:0:0:1:1;4:DP-2:0:0:1:1;"),
            vec!["DP-2"]
        );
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
    fn the_lists_come_together() {
        let lists = Lists::parse(OUTPUTS, WINDOWS);
        assert_eq!(lists.screens, vec!["DP-2", "HDMI-A-1"]);
        assert_eq!(lists.windows, vec![3_735_928_559, 42]);
        assert_eq!(Lists::parse("", ""), Lists::default());
    }
}
