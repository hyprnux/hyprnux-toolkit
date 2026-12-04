//! The label rule, pure: from a key's level-1 and level-2 keysyms to the text
//! shown for it.

use xkbcommon_dl::keysyms as k;

/// One level of a key: its first keysym, and the character it types (none
/// for a dead key or a function key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Level {
    pub keysym: u32,
    pub ch: Option<char>,
}

/// The spacing character shown for a dead key, keyed by its keysym. The names
/// are the canonical ones (`dead_tilde` is also `dead_perispomeni`: same
/// keysym, same entry).
pub const DEAD_KEYS: [(&str, u32, char); 13] = [
    ("dead_circumflex", k::dead_circumflex, '^'),
    ("dead_diaeresis", k::dead_diaeresis, '¨'),
    ("dead_grave", k::dead_grave, '`'),
    ("dead_acute", k::dead_acute, '´'),
    ("dead_tilde", k::dead_tilde, '~'),
    ("dead_cedilla", k::dead_cedilla, '¸'),
    ("dead_abovering", k::dead_abovering, '˚'),
    ("dead_caron", k::dead_caron, 'ˇ'),
    ("dead_breve", k::dead_breve, '˘'),
    ("dead_doubleacute", k::dead_doubleacute, '˝'),
    ("dead_macron", k::dead_macron, '¯'),
    ("dead_abovedot", k::dead_abovedot, '˙'),
    ("dead_ogonek", k::dead_ogonek, '˛'),
];

/// The rule (crate docs): a digit at level 1 or 2, else level 1's character,
/// else `code:NN`. Level 2 only ever counts for a digit.
pub(crate) fn choose(code: u32, level1: Option<Level>, level2: Option<Level>) -> String {
    let digit = [level1, level2]
        .into_iter()
        .flatten()
        .find_map(|level| level.ch.filter(char::is_ascii_digit));
    digit
        .or_else(|| level1.and_then(shown))
        .map(display)
        .unwrap_or_else(|| format!("code:{code}"))
}

/// The character a level shows: what it types when that is printable, or a
/// dead key's spacing character.
fn shown(level: Level) -> Option<char> {
    level.ch.filter(|&c| printable(c)).or_else(|| {
        DEAD_KEYS
            .iter()
            .find(|(_, keysym, _)| *keysym == level.keysym)
            .map(|&(_, _, spacing)| spacing)
    })
}

/// Visible on its own: not a control character, not a space.
pub(crate) fn printable(c: char) -> bool {
    !c.is_control() && !c.is_whitespace()
}

/// A letter in upper case, when it has one that maps back to it: `ü` is `Ü`,
/// `ß` stays `ß` (its upper case is two letters) and `µ` stays `µ` (its upper
/// case is the Greek `Μ`, whose lower case is `μ`, another character).
pub(crate) fn display(c: char) -> String {
    if c.is_alphabetic() {
        let mut upper = c.to_uppercase();
        if let (Some(u), None) = (upper.next(), upper.next()) {
            let mut lower = u.to_lowercase();
            if u != c && lower.next() == Some(c) && lower.next().is_none() {
                return u.to_string();
            }
        }
    }
    c.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(c: char) -> Option<Level> {
        Some(Level {
            keysym: c as u32,
            ch: Some(c),
        })
    }

    fn dead(keysym: u32) -> Option<Level> {
        Some(Level { keysym, ch: None })
    }

    #[test]
    fn a_digit_at_either_level_wins() {
        assert_eq!(choose(10, typed('&'), typed('1')), "1");
        assert_eq!(choose(10, typed('1'), typed('!')), "1");
        assert_eq!(choose(10, dead(k::dead_circumflex), typed('9')), "9");
    }

    #[test]
    fn otherwise_the_level1_character() {
        assert_eq!(choose(61, typed('!'), typed('§')), "!");
        assert_eq!(choose(61, typed('/'), typed('?')), "/");
    }

    #[test]
    fn a_dead_key_shows_its_spacing_character() {
        for (name, keysym, spacing) in DEAD_KEYS {
            assert_eq!(
                choose(34, dead(keysym), None),
                spacing.to_string(),
                "{name}"
            );
        }
        assert_eq!(k::dead_perispomeni, k::dead_tilde);
    }

    #[test]
    fn level2_only_counts_for_a_digit() {
        let backspace = Some(Level {
            keysym: k::BackSpace,
            ch: Some('\u{8}'),
        });
        assert_eq!(choose(22, backspace, typed('x')), "code:22");
        assert_eq!(choose(65, typed(' '), typed('_')), "code:65");
        assert_eq!(choose(22, dead(k::F1), dead(k::dead_ogonek)), "code:22");
    }

    #[test]
    fn the_last_resort_is_the_code() {
        assert_eq!(choose(94, None, None), "code:94");
        assert_eq!(
            choose(22, dead(k::BackSpace), dead(k::BackSpace)),
            "code:22"
        );
    }

    #[test]
    fn letters_show_in_upper_case_when_they_have_one() {
        assert_eq!(display('m'), "M");
        assert_eq!(display('ü'), "Ü");
        assert_eq!(display('ù'), "Ù");
        assert_eq!(display('ß'), "ß");
        assert_eq!(display('µ'), "µ");
        assert_eq!(display('ı'), "ı");
        assert_eq!(display('é'), "É");
        assert_eq!(display('$'), "$");
        assert_eq!(display('²'), "²");
        assert_eq!(display('Ä'), "Ä");
    }
}
