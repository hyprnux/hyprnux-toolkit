//! What a physical key prints in the keyboard layout Hyprland binds by.
//!
//! Hyprland matches a bind written with a key name (`SUPER + slash`) against
//! the keysym the key gives at level 1, with no modifier, in the first layout
//! of `input:kb_layout`. A name that needs Shift in that layout (`1` on
//! AZERTY) is never reached, so the digits and punctuation of the main block
//! are bound by physical key instead: `code:NN`, the xkb keycode (the evdev
//! code plus 8), the same position in every layout.
//! [`LAYOUT_DEPENDENT_CODES`] is that set.
//!
//! A `code:NN` means nothing to a reader, so this crate turns it back into
//! the character of the current layout. It is pure: it never runs a process.
//! The caller runs `hyprctl` itself (`getoption input:kb_layout -j`, and
//! `kb_variant`, `kb_model`, `kb_options`, `kb_file`, `kb_rules`, then
//! `devices -j`) and hands the answers to [`trusted_names`], which gives the
//! names to compile only when Hyprland's bind keymap is theirs: no
//! `kb_file`, no `kb_rules`, no keyboard with a layout or rules of its own.
//! Elsewhere `code:NN` stays as it is.
//!
//! ```
//! # fn main() -> Result<(), hyprnux_keylabels::Error> {
//! use hyprnux_keylabels::{KbNames, Keymap};
//!
//! let keymap = Keymap::new(&KbNames::new("fr,us", "", "", ""))?;
//! assert_eq!(keymap.label(10), "1"); // `&` at level 1, `1` with Shift
//! assert_eq!(keymap.label(61), "!");
//! assert_eq!(keymap.label(34), "^"); // a dead key
//! # Ok(())
//! # }
//! ```
//!
//! # The rule
//!
//! For a code, in group 0 of the keymap compiled with rules `evdev`:
//!
//! 1. a digit `0`–`9` at level 1 or 2 is shown (AZERTY's `&` key shows `1`,
//!    so « SUPER + 1 » still reads as workspace 1);
//! 2. else level 1's character;
//! 3. a dead key shows its spacing character, from a fixed table on its
//!    keysym: `^ ¨ ` ´ ~ ¸ ˚ ˇ ˘ ˝ ¯ ˙ ˛`;
//! 4. else `code:NN`: level 2 only ever counts for a digit.
//!
//! A character is shown when it is visible on its own (not a control
//! character, not a space). A letter shows in upper case when it has a
//! one-character upper case that maps back to it (`ü` is `Ü`; `ß` and `µ`
//! stay as they are).
//!
//! [`Keymap::level1_keysym_name`] gives the other side: the key name a bind
//! must use to fire on a code in this layout (`v` for code 60 in Dvorak), so
//! a caller can tell that `SUPER + code:60` and `SUPER + V` are one key.
//!
//! [`Keymap::keycap`] gives what a key prints as a keycap of a real
//! keyboard shows it, for drawing a keyboard: its level-1 character and,
//! when Shift gives another one, its level-2 character ([`Keycap`]), each
//! a [`Glyph`] marked when it is a dead key (shown by the same spacing
//! character, or, for an accent without one, by its combining mark on a
//! dotted circle, as a combining mark a key types is). No digit rule
//! there: AZERTY's first key is `&`, `1` with Shift. A letter shows once,
//! in upper case.
//!
//! The keypad keys (`code:79`…`code:90`, and the rest of the keypad) are
//! bound by code too, but what they are does not depend on the layout:
//! [`keypad_key`] is a fixed table from the code to a [`KeypadKey`], which
//! the caller words in its own language. It needs no keymap, so it holds
//! when [`trusted_names`] gives none, and [`LAYOUT_DEPENDENT_CODES`] does
//! not list them. [`Keymap::label`] is not for these keys: it does not know
//! the key is on the keypad, and shows its `1` as the digit row's.
//!
//! libxkbcommon is opened at run time; without it, [`Keymap::new`] returns
//! [`Error::LibraryMissing`].

mod error;
mod keycap;
mod keymap;
mod keypad;
mod label;
mod names;
mod trust;

use std::collections::BTreeMap;

pub use error::Error;
pub use keycap::{Glyph, Keycap};
pub use keymap::{keysym_from_name, Keymap, RULES};
pub use keypad::{keypad_key, KeypadKey};
pub use label::DEAD_KEYS;
pub use names::{getoption_str, KbNames, FALLBACK_LAYOUT, GETOPTION_EMPTY};
pub use trust::{trusted_names, HyprlandAnswers};

/// The keys of the main block whose character depends on the layout, by xkb
/// keycode (US names): `1`–`0` (10–19), `-` `=` (20, 21), `[` `]` (34, 35),
/// `;` `'` `` ` `` (47–49), `\` (51), `,` `.` `/` (59–61) and the extra ISO
/// key, `<` on AZERTY (94). Bind these as `code:NN`; letters and named keys
/// keep their names.
///
/// The shell's key-label table must be kept in sync with this crate: a key
/// added here goes there too.
pub const LAYOUT_DEPENDENT_CODES: [u32; 22] = [
    10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 34, 35, 47, 48, 49, 51, 59, 60, 61, 94,
];

/// Whether `code` is one of [`LAYOUT_DEPENDENT_CODES`].
pub fn is_layout_dependent(code: u32) -> bool {
    LAYOUT_DEPENDENT_CODES.contains(&code)
}

/// [`Keymap::label`] for each of `codes`, by code.
pub fn labels(keymap: &Keymap, codes: impl IntoIterator<Item = u32>) -> BTreeMap<u32, String> {
    codes
        .into_iter()
        .map(|code| (code, keymap.label(code)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_dependent_set() {
        let expected: Vec<u32> = (10..=21)
            .chain([34, 35, 47, 48, 49, 51, 59, 60, 61, 94])
            .collect();
        assert_eq!(LAYOUT_DEPENDENT_CODES.to_vec(), expected);
        for code in 0..300 {
            assert_eq!(
                is_layout_dependent(code),
                expected.contains(&code),
                "{code}"
            );
        }
        // Letters, Return, Tab, the keypad and F1 stay named.
        for code in [24, 38, 36, 23, 79, 90, 67] {
            assert!(!is_layout_dependent(code), "{code}");
        }
    }
}
