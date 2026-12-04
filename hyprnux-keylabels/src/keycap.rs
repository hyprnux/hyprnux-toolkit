//! [`Keycap`]: what a key prints at its two first levels, as a keycap of a
//! real keyboard shows it. Pure: from a key's level-1 and level-2 keysyms.

use xkbcommon_dl::keysyms as k;

use crate::label::{self, Level, DEAD_KEYS};

/// The dotted circle a combining mark is shown on, as character charts do.
const DOTTED_CIRCLE: char = '\u{25cc}';

/// The dead keys [`DEAD_KEYS`] doesn't list, and what a keycap shows for
/// each: its combining accent on [`DOTTED_CIRCLE`], or a spacing character
/// where the accent has none that reads on its own (`¤` for
/// `dead_currency`, the kana marks). A dead key of the range xkb keeps
/// for them that is in neither table shows the circle alone.
const OTHER_DEAD_KEYS: [(u32, &str); 26] = [
    (k::dead_iota, "\u{25cc}\u{345}"),
    (k::dead_voiced_sound, "\u{309b}"),
    (k::dead_semivoiced_sound, "\u{309c}"),
    (k::dead_belowdot, "\u{25cc}\u{323}"),
    (k::dead_hook, "\u{25cc}\u{309}"),
    (k::dead_horn, "\u{25cc}\u{31b}"),
    (k::dead_stroke, "\u{25cc}\u{335}"),
    (k::dead_abovecomma, "\u{25cc}\u{313}"),
    (k::dead_abovereversedcomma, "\u{25cc}\u{314}"),
    (k::dead_doublegrave, "\u{25cc}\u{30f}"),
    (k::dead_belowring, "\u{25cc}\u{325}"),
    (k::dead_belowmacron, "\u{25cc}\u{331}"),
    (k::dead_belowcircumflex, "\u{25cc}\u{32d}"),
    (k::dead_belowtilde, "\u{25cc}\u{330}"),
    (k::dead_belowbreve, "\u{25cc}\u{32e}"),
    (k::dead_belowdiaeresis, "\u{25cc}\u{324}"),
    (k::dead_invertedbreve, "\u{25cc}\u{311}"),
    (k::dead_belowcomma, "\u{25cc}\u{326}"),
    (k::dead_currency, "\u{a4}"),
    (k::dead_hamza, "\u{25cc}\u{654}"),
    (k::dead_lowline, "\u{25cc}\u{332}"),
    (k::dead_aboveverticalline, "\u{25cc}\u{30d}"),
    (k::dead_belowverticalline, "\u{25cc}\u{329}"),
    (k::dead_longsolidusoverlay, "\u{25cc}\u{338}"),
    (k::dead_schwa, "\u{259}"),
    (k::dead_SCHWA, "\u{18f}"),
];

/// One character printed on a keycap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    /// What is shown: the character the level types (a combining mark on
    /// a dotted circle, `◌̀`), or a dead key's accent: its spacing
    /// character (`´` for `dead_acute`), else its combining mark on the
    /// circle (`◌̉` for `dead_hook`).
    pub text: String,
    /// A dead key: it types nothing itself, it accents the next letter.
    pub dead: bool,
}

/// What a key prints without and with Shift, the way a keycap shows it: a
/// letter once, in upper case (`A`, not `a` and `A`); any other key its
/// base character and, when Shift gives another one, that one too (`&`
/// and `1` on AZERTY's first key).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keycap {
    /// Level 1, the key alone. `None` when it prints nothing visible (a
    /// control key, a space, a function key).
    pub base: Option<Glyph>,
    /// Level 2, with Shift, when it differs from [`Self::base`]: `None` for
    /// a letter and for a key whose Shift gives the same thing or nothing.
    pub shifted: Option<Glyph>,
}

/// The rule (see [`Keycap`]).
pub(crate) fn choose(level1: Option<Level>, level2: Option<Level>) -> Keycap {
    let base = level1.and_then(glyph);
    let shifted = level2.and_then(glyph);
    if let Some(letter) = base.as_ref().and_then(lone_letter) {
        let upper = label::display(letter);
        let paired = shifted
            .as_ref()
            .is_none_or(|shifted| !shifted.dead && shifted.text == upper);
        if paired {
            return Keycap {
                base: Some(Glyph {
                    text: upper,
                    dead: false,
                }),
                shifted: None,
            };
        }
    }
    let shifted = shifted.filter(|shifted| Some(shifted) != base.as_ref());
    Keycap { base, shifted }
}

/// What a level shows: the character it types when that is visible on its
/// own (a combining mark on a dotted circle), else a dead key's accent.
fn glyph(level: Level) -> Option<Glyph> {
    if let Some(c) = level.ch.filter(|&c| label::printable(c)) {
        let text = if combining(c) {
            format!("{DOTTED_CIRCLE}{c}")
        } else {
            c.to_string()
        };
        return Some(Glyph { text, dead: false });
    }
    dead_accent(level.keysym).map(|text| Glyph { text, dead: true })
}

/// What a dead key shows: its spacing character from [`DEAD_KEYS`], else
/// [`OTHER_DEAD_KEYS`]' text, else, for any other keysym of xkb's dead
/// keys (`0xfe50`–`0xfe93`, without the AccessX keys `0xfe70`–`0xfe7f`
/// between them), the dotted circle alone. `None` for a keysym that is no
/// dead key.
fn dead_accent(keysym: u32) -> Option<String> {
    if let Some(&(_, _, spacing)) = DEAD_KEYS.iter().find(|(_, dead, _)| *dead == keysym) {
        return Some(spacing.to_string());
    }
    if let Some(&(_, text)) = OTHER_DEAD_KEYS.iter().find(|(dead, _)| *dead == keysym) {
        return Some(text.to_string());
    }
    let dead_range = (0xfe50..=0xfe93).contains(&keysym) && !(0xfe70..=0xfe7f).contains(&keysym);
    dead_range.then(|| DOTTED_CIRCLE.to_string())
}

/// A combining mark, which draws over the character before it: Unicode's
/// blocks of combining marks, and the kana sound marks.
fn combining(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036f
            | 0x1ab0..=0x1aff
            | 0x1dc0..=0x1dff
            | 0x20d0..=0x20ff
            | 0xfe20..=0xfe2f
            | 0x3099..=0x309a
    )
}

/// The glyph's character when it is one lower-case letter.
fn lone_letter(glyph: &Glyph) -> Option<char> {
    let mut chars = glyph.text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !glyph.dead && c.is_lowercase() => Some(c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xkbcommon_dl::keysyms as k;

    fn typed(c: char) -> Option<Level> {
        Some(Level {
            keysym: c as u32,
            ch: Some(c),
        })
    }

    fn dead(keysym: u32) -> Option<Level> {
        Some(Level { keysym, ch: None })
    }

    fn shown(text: &str) -> Option<Glyph> {
        Some(Glyph {
            text: text.into(),
            dead: false,
        })
    }

    fn dead_glyph(text: &str) -> Option<Glyph> {
        Some(Glyph {
            text: text.into(),
            dead: true,
        })
    }

    #[test]
    fn a_letter_shows_once_in_upper_case() {
        assert_eq!(
            choose(typed('a'), typed('A')),
            Keycap {
                base: shown("A"),
                shifted: None
            }
        );
        assert_eq!(choose(typed('ü'), typed('Ü')).base, shown("Ü"));
        // No level 2 at all: still a letter.
        assert_eq!(choose(typed('q'), None).base, shown("Q"));
    }

    #[test]
    fn a_letter_whose_shift_is_another_character_shows_both() {
        // Swiss French: `è` alone, `ü` with Shift.
        assert_eq!(
            choose(typed('è'), typed('ü')),
            Keycap {
                base: shown("è"),
                shifted: shown("ü")
            }
        );
        // `ß` has no one-letter upper case: `ß` and `?`.
        assert_eq!(
            choose(typed('ß'), typed('?')),
            Keycap {
                base: shown("ß"),
                shifted: shown("?")
            }
        );
    }

    #[test]
    fn any_other_key_shows_its_base_and_its_shifted_character() {
        assert_eq!(
            choose(typed('&'), typed('1')),
            Keycap {
                base: shown("&"),
                shifted: shown("1")
            }
        );
        assert_eq!(
            choose(typed('²'), None),
            Keycap {
                base: shown("²"),
                shifted: None
            }
        );
        // The same character at both levels shows once.
        assert_eq!(choose(typed('/'), typed('/')).shifted, None);
    }

    #[test]
    fn a_dead_key_shows_its_spacing_character_marked_dead() {
        assert_eq!(
            choose(dead(k::dead_circumflex), dead(k::dead_diaeresis)),
            Keycap {
                base: dead_glyph("^"),
                shifted: dead_glyph("¨")
            }
        );
        assert_eq!(
            choose(typed('6'), dead(k::dead_circumflex)),
            Keycap {
                base: shown("6"),
                shifted: dead_glyph("^")
            }
        );
        // A dead `^` and a typed `^` are two things.
        assert_eq!(
            choose(dead(k::dead_circumflex), typed('^')).shifted,
            shown("^")
        );
    }

    #[test]
    fn a_dead_key_the_table_lacks_shows_its_accent_on_a_dotted_circle() {
        assert_eq!(
            choose(dead(k::dead_hook), dead(k::dead_belowdot)),
            Keycap {
                base: dead_glyph("\u{25cc}\u{309}"),
                shifted: dead_glyph("\u{25cc}\u{323}")
            }
        );
        assert_eq!(choose(dead(k::dead_currency), None).base, dead_glyph("¤"));
        // In xkb's range of dead keys, with no accent to show: the circle.
        assert_eq!(choose(dead(k::dead_greek), None).base, dead_glyph("◌"));
        assert_eq!(choose(dead(k::dead_a), None).base, dead_glyph("◌"));
        // Every dead keysym shows something, marked dead.
        for keysym in (0xfe50..=0xfe6f).chain(0xfe80..=0xfe93) {
            let base = choose(dead(keysym), None).base;
            assert!(base.as_ref().is_some_and(|glyph| glyph.dead), "{keysym:#x}");
        }
        // The AccessX keys sit in that range but are no dead keys.
        assert_eq!(choose(dead(k::AccessX_Enable), None), Keycap::default());
        assert_eq!(choose(dead(k::AudibleBell_Enable), None), Keycap::default());
    }

    #[test]
    fn a_typed_combining_mark_shows_on_a_dotted_circle() {
        // Vietnamese: the key types U+0300 itself, not a dead key.
        assert_eq!(
            choose(typed('\u{300}'), typed('%')),
            Keycap {
                base: shown("\u{25cc}\u{300}"),
                shifted: shown("%")
            }
        );
    }

    #[test]
    fn nothing_visible_shows_nothing() {
        let backspace = Some(Level {
            keysym: k::BackSpace,
            ch: Some('\u{8}'),
        });
        assert_eq!(choose(backspace, None), Keycap::default());
        assert_eq!(choose(typed(' '), typed('\u{a0}')), Keycap::default());
        assert_eq!(choose(None, None), Keycap::default());
    }
}
