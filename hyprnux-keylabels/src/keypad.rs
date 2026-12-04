//! The keypad keys, by xkb keycode: which key a `code:NN` is, in every
//! layout.
//!
//! A keypad key is bound by physical key too (`SUPER + code:87`), because
//! its keysym depends on Num Lock (`KP_1` or `KP_End`). Unlike the main
//! block, what the key *is* never depends on the layout: code 87 is the
//! keypad's `1` key whatever `input:kb_layout` says. So [`keypad_key`] is a
//! fixed table, with no keymap behind it, and gives a [`KeypadKey`] for the
//! caller to word in its own language: this crate has no i18n.

/// One key of the numeric keypad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeypadKey {
    /// The keypad `0` key.
    Digit0,
    /// The keypad `1` key.
    Digit1,
    /// The keypad `2` key.
    Digit2,
    /// The keypad `3` key.
    Digit3,
    /// The keypad `4` key.
    Digit4,
    /// The keypad `5` key.
    Digit5,
    /// The keypad `6` key.
    Digit6,
    /// The keypad `7` key.
    Digit7,
    /// The keypad `8` key.
    Digit8,
    /// The keypad `9` key.
    Digit9,
    /// The decimal separator key (`.` or `,`, by layout).
    Decimal,
    /// The keypad `+`.
    Add,
    /// The keypad `-`.
    Subtract,
    /// The keypad `*`.
    Multiply,
    /// The keypad `/`.
    Divide,
    /// The keypad Enter.
    Enter,
    /// The keypad `=`, which some keyboards have.
    Equal,
    /// The keypad comma (`KEY_KPCOMMA`), which some keyboards have.
    Comma,
}

impl KeypadKey {
    /// Every keypad key (`0`–`9` first, then the operators).
    pub const ALL: [KeypadKey; 18] = [
        KeypadKey::Digit0,
        KeypadKey::Digit1,
        KeypadKey::Digit2,
        KeypadKey::Digit3,
        KeypadKey::Digit4,
        KeypadKey::Digit5,
        KeypadKey::Digit6,
        KeypadKey::Digit7,
        KeypadKey::Digit8,
        KeypadKey::Digit9,
        KeypadKey::Decimal,
        KeypadKey::Add,
        KeypadKey::Subtract,
        KeypadKey::Multiply,
        KeypadKey::Divide,
        KeypadKey::Enter,
        KeypadKey::Equal,
        KeypadKey::Comma,
    ];

    /// The xkb keycode of this key (the evdev code + 8), the `NN` of its
    /// `code:NN` bind.
    pub const fn code(self) -> u32 {
        match self {
            KeypadKey::Digit0 => 90,
            KeypadKey::Digit1 => 87,
            KeypadKey::Digit2 => 88,
            KeypadKey::Digit3 => 89,
            KeypadKey::Digit4 => 83,
            KeypadKey::Digit5 => 84,
            KeypadKey::Digit6 => 85,
            KeypadKey::Digit7 => 79,
            KeypadKey::Digit8 => 80,
            KeypadKey::Digit9 => 81,
            KeypadKey::Decimal => 91,
            KeypadKey::Add => 86,
            KeypadKey::Subtract => 82,
            KeypadKey::Multiply => 63,
            KeypadKey::Divide => 106,
            KeypadKey::Enter => 104,
            KeypadKey::Equal => 125,
            KeypadKey::Comma => 129,
        }
    }

    /// The digit, for `Digit0`..`Digit9`.
    pub const fn digit(self) -> Option<u8> {
        match self {
            KeypadKey::Digit0 => Some(0),
            KeypadKey::Digit1 => Some(1),
            KeypadKey::Digit2 => Some(2),
            KeypadKey::Digit3 => Some(3),
            KeypadKey::Digit4 => Some(4),
            KeypadKey::Digit5 => Some(5),
            KeypadKey::Digit6 => Some(6),
            KeypadKey::Digit7 => Some(7),
            KeypadKey::Digit8 => Some(8),
            KeypadKey::Digit9 => Some(9),
            _ => None,
        }
    }

    /// The xkb keysym name of the key with Num Lock on, which is how a bind
    /// writes it by name (`KP_1`), and how a search can spell it
    /// (`kp_1`).
    pub const fn keysym_name(self) -> &'static str {
        match self {
            KeypadKey::Digit0 => "KP_0",
            KeypadKey::Digit1 => "KP_1",
            KeypadKey::Digit2 => "KP_2",
            KeypadKey::Digit3 => "KP_3",
            KeypadKey::Digit4 => "KP_4",
            KeypadKey::Digit5 => "KP_5",
            KeypadKey::Digit6 => "KP_6",
            KeypadKey::Digit7 => "KP_7",
            KeypadKey::Digit8 => "KP_8",
            KeypadKey::Digit9 => "KP_9",
            KeypadKey::Decimal => "KP_Decimal",
            KeypadKey::Add => "KP_Add",
            KeypadKey::Subtract => "KP_Subtract",
            KeypadKey::Multiply => "KP_Multiply",
            KeypadKey::Divide => "KP_Divide",
            KeypadKey::Enter => "KP_Enter",
            KeypadKey::Equal => "KP_Equal",
            KeypadKey::Comma => "KP_Separator",
        }
    }
}

/// The keypad key an xkb keycode is, in every layout; `None` for any other
/// code. A pure table: it does not read the layout, and is not part of
/// [`LAYOUT_DEPENDENT_CODES`](crate::LAYOUT_DEPENDENT_CODES).
pub fn keypad_key(code: u32) -> Option<KeypadKey> {
    KeypadKey::ALL.into_iter().find(|key| key.code() == code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The evdev codes of linux/input-event-codes.h, + 8: `KEY_KP7` is 71
    /// (xkb 79) and so on, written out here from the header, not from
    /// [`KeypadKey::code`].
    const EVDEV: [(u32, KeypadKey); 18] = [
        (71 + 8, KeypadKey::Digit7),
        (72 + 8, KeypadKey::Digit8),
        (73 + 8, KeypadKey::Digit9),
        (74 + 8, KeypadKey::Subtract),
        (75 + 8, KeypadKey::Digit4),
        (76 + 8, KeypadKey::Digit5),
        (77 + 8, KeypadKey::Digit6),
        (78 + 8, KeypadKey::Add),
        (79 + 8, KeypadKey::Digit1),
        (80 + 8, KeypadKey::Digit2),
        (81 + 8, KeypadKey::Digit3),
        (82 + 8, KeypadKey::Digit0),
        (83 + 8, KeypadKey::Decimal),
        (55 + 8, KeypadKey::Multiply),
        (96 + 8, KeypadKey::Enter),
        (98 + 8, KeypadKey::Divide),
        (117 + 8, KeypadKey::Equal),
        (121 + 8, KeypadKey::Comma),
    ];

    #[test]
    fn every_keypad_code_is_its_key() {
        for (code, key) in EVDEV {
            assert_eq!(keypad_key(code), Some(key), "code {code}");
            assert_eq!(key.code(), code, "{key:?}");
        }
        assert_eq!(keypad_key(87), Some(KeypadKey::Digit1));
        assert_eq!(keypad_key(90), Some(KeypadKey::Digit0));
    }

    #[test]
    fn the_table_holds_each_key_and_code_once() {
        let mut codes: Vec<u32> = KeypadKey::ALL.iter().map(|key| key.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), KeypadKey::ALL.len());
        let mut keys = KeypadKey::ALL.to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), KeypadKey::ALL.len());
        let mut evdev: Vec<u32> = EVDEV.iter().map(|&(code, _)| code).collect();
        evdev.sort_unstable();
        assert_eq!(evdev, codes);
    }

    #[test]
    fn no_other_code_is_a_keypad_key() {
        let known: Vec<u32> = EVDEV.iter().map(|&(code, _)| code).collect();
        for code in 0..400 {
            assert_eq!(keypad_key(code).is_some(), known.contains(&code), "{code}");
        }
        // The digit row, the letters, Return and F1 are not keypad keys.
        for code in [10, 19, 24, 36, 67] {
            assert_eq!(keypad_key(code), None, "{code}");
        }
    }

    #[test]
    fn digits_and_keysym_names() {
        let digits: Vec<Option<u8>> = KeypadKey::ALL.iter().map(|k| k.digit()).collect();
        let expected: Vec<Option<u8>> = (0..=9).map(Some).chain([None; 8]).collect();
        assert_eq!(digits, expected);
        assert_eq!(KeypadKey::Digit1.keysym_name(), "KP_1");
        assert_eq!(KeypadKey::Decimal.keysym_name(), "KP_Decimal");
        assert_eq!(KeypadKey::Enter.keysym_name(), "KP_Enter");
        for key in KeypadKey::ALL {
            assert!(key.keysym_name().starts_with("KP_"), "{key:?}");
        }
    }

    /// The table is no layout's business: no keypad code is a layout
    /// dependent one.
    #[test]
    fn keypad_codes_are_not_layout_dependent() {
        for key in KeypadKey::ALL {
            assert!(!crate::is_layout_dependent(key.code()), "{key:?}");
        }
    }
}
