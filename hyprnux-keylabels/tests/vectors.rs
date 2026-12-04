//! The labels libxkbcommon gives for the layout-dependent keys, in a few
//! layouts. These need libxkbcommon and xkeyboard-config installed; without
//! them they fail, saying so.

use std::collections::BTreeMap;

use hyprnux_keylabels::{labels, Error, KbNames, Keymap, LAYOUT_DEPENDENT_CODES};

/// The codes of the table, in its column order.
const CODES: [u32; 21] = [
    10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 34, 35, 47, 48, 49, 51, 59, 60, 61,
];

fn keymap(layout: &str, variant: &str) -> Keymap {
    keymap_names(&KbNames::new(layout, variant, "", ""))
}

/// Compiles `names`, or fails saying what these tests need.
fn keymap_names(names: &KbNames) -> Keymap {
    match Keymap::new(names) {
        Ok(keymap) => keymap,
        Err(Error::LibraryMissing) => {
            panic!("these tests need libxkbcommon (libxkbcommon.so.0), which couldn't be loaded")
        }
        Err(error) => panic!(
            "couldn't compile {names:?} ({error}); these tests need \
             xkeyboard-config installed (/usr/share/X11/xkb)"
        ),
    }
}

/// Checks one row: `expected` is the labels of [`CODES`], space-separated.
fn assert_row(layout: &str, variant: &str, expected: &str) {
    let expected: Vec<&str> = expected.split(' ').collect();
    assert_eq!(expected.len(), CODES.len(), "{layout}:{variant} row length");
    let keymap = keymap(layout, variant);
    let got = labels(&keymap, CODES);
    let mismatches: Vec<String> = CODES
        .iter()
        .zip(&expected)
        .filter(|(code, want)| got[code] != **want)
        .map(|(code, want)| format!("code {code}: want {want:?}, got {:?}", got[code]))
        .collect();
    assert!(
        mismatches.is_empty(),
        "{layout}:{variant}: {}",
        mismatches.join("; ")
    );
}

#[test]
fn us() {
    assert_row("us", "", r"1 2 3 4 5 6 7 8 9 0 - = [ ] ; ' ` \ , . /");
}

#[test]
fn fr_shows_digits_and_dead_keys() {
    // Level 1 is `& é " ' ( - è _ ç à`; the digits are at level 2.
    // 34 is dead_circumflex, 48 is `ù`.
    assert_row("fr", "", "1 2 3 4 5 6 7 8 9 0 ) = ^ $ M Ù ² * ; : !");
}

#[test]
fn de() {
    // 21 is dead_acute, 49 dead_circumflex; `ß` has no single upper case.
    assert_row("de", "", "1 2 3 4 5 6 7 8 9 0 ß ´ Ü + Ö Ä ^ # , . -");
}

#[test]
fn be() {
    // `µ` stays `µ`: its upper case is the Greek capital mu.
    assert_row("be", "", "1 2 3 4 5 6 7 8 9 0 ) - ^ $ M Ù ² µ ; : =");
}

#[test]
fn ch_fr() {
    // 21 is dead_circumflex, 35 dead_diaeresis.
    assert_row("ch", "fr", "1 2 3 4 5 6 7 8 9 0 ' ^ È ¨ É À § $ , . -");
}

#[test]
fn us_dvorak() {
    assert_row("us", "dvorak", r"1 2 3 4 5 6 7 8 9 0 [ ] / = S - ` \ W V Z");
}

#[test]
fn the_iso_key() {
    assert_eq!(keymap("fr", "").label(94), "<");
    assert_eq!(keymap("de", "").label(94), "<");
}

#[test]
fn every_layout_dependent_code_has_a_label() {
    for (layout, variant) in [
        ("us", ""),
        ("fr", ""),
        ("de", ""),
        ("be", ""),
        ("ch", "fr"),
        ("us", "dvorak"),
    ] {
        let got = labels(&keymap(layout, variant), LAYOUT_DEPENDENT_CODES);
        assert_eq!(got.len(), LAYOUT_DEPENDENT_CODES.len());
        for (code, label) in got {
            assert!(!label.is_empty(), "{layout}:{variant} {code}");
        }
    }
}

#[test]
fn an_unbound_code_is_its_code() {
    assert_eq!(keymap("us", "").label(1), "code:1");
}

#[test]
fn an_empty_layout_is_us() {
    let names = KbNames::new("", "", "", "");
    assert_eq!(names.layout, "us");
    let empty = keymap("", "");
    let us = keymap("us", "");
    assert_eq!(labels(&empty, CODES), labels(&us, CODES));
}

#[test]
fn only_the_first_layout_counts() {
    let both = keymap_names(&KbNames::new("us,fr", "", "", ""));
    assert_eq!(both.label(61), "/");
    assert_eq!(both.names().layout, "us");
    let both = keymap_names(&KbNames::new("fr,us", "", "", ""));
    assert_eq!(both.label(61), "!");
}

#[test]
fn a_short_variant_list_leaves_the_default_variant() {
    // `us,us` with only `dvorak` for the second: the first is plain US.
    let keymap = keymap_names(&KbNames::new("us,us", ",dvorak", "", ""));
    assert_eq!(keymap.label(47), ";");
    // One variant for two layouts: it is the first's.
    let keymap = keymap_names(&KbNames::new("us,fr", "dvorak", "", ""));
    assert_eq!(keymap.label(47), "S");
}

#[test]
fn an_unknown_layout_is_an_error() {
    let names = KbNames::new("not-a-layout", "", "", "");
    assert_eq!(Keymap::new(&names).unwrap_err(), Error::Compile(names));
    let names = KbNames::new("us", "not-a-variant", "", "");
    assert_eq!(Keymap::new(&names).unwrap_err(), Error::Compile(names));
}

#[test]
fn a_nul_in_a_name_is_an_error() {
    let names = KbNames::new("us\0fr", "", "", "");
    assert!(matches!(Keymap::new(&names), Err(Error::NulInName(_))));
}

#[test]
fn from_getoption_answers_to_labels() {
    let answer = |option: &str, value: &str| {
        format!(r#"{{"option": "{option}", "str": "{value}", "set": true }}"#)
    };
    let names = KbNames::from_getoption_json(
        &answer("input:kb_layout", "fr,us"),
        &answer("input:kb_variant", ""),
        &answer("input:kb_model", "pc105"),
        &answer("input:kb_options", "caps:escape"),
    )
    .unwrap();
    let got = labels(&keymap_names(&names), [10, 60, 61]);
    let expected: BTreeMap<u32, String> = [(10, "1"), (60, ":"), (61, "!")]
        .into_iter()
        .map(|(code, label)| (code, label.to_string()))
        .collect();
    assert_eq!(got, expected);
}

/// Hyprland's answer for an empty string option, as an unset one gives.
fn unset(option: &str) -> String {
    format!(r#"{{"option": "{option}", "str": "[[EMPTY]]", "set": false }}"#)
}

#[test]
fn unset_getoption_answers_are_the_plain_layout() {
    let names = KbNames::from_getoption_json(
        r#"{"option": "input:kb_layout", "str": "fr", "set": true }"#,
        &unset("input:kb_variant"),
        &unset("input:kb_model"),
        &unset("input:kb_options"),
    )
    .unwrap();
    assert_eq!(names, KbNames::new("fr", "", "", ""));
    assert_eq!(
        labels(&keymap_names(&names), CODES),
        labels(&keymap("fr", ""), CODES)
    );
}

#[test]
fn an_unset_getoption_layout_is_us() {
    let names = KbNames::from_getoption_json(
        &unset("input:kb_layout"),
        &unset("input:kb_variant"),
        &unset("input:kb_model"),
        &unset("input:kb_options"),
    )
    .unwrap();
    assert_eq!(names.layout, "us");
    assert_eq!(
        labels(&keymap_names(&names), CODES),
        labels(&keymap("us", ""), CODES)
    );
}

#[test]
fn level1_keysym_names_are_the_bind_spelling() {
    let us = keymap("us", "");
    assert_eq!(us.level1_keysym_name(10).as_deref(), Some("1"));
    assert_eq!(us.level1_keysym_name(20).as_deref(), Some("minus"));
    assert_eq!(us.level1_keysym_name(61).as_deref(), Some("slash"));
    assert_eq!(us.level1_keysym_name(60).as_deref(), Some("period"));
    // A letter is its lower-case keysym: `SUPER + V` names it whatever its
    // case.
    assert_eq!(us.level1_keysym_name(55).as_deref(), Some("v"));
    let fr = keymap("fr", "");
    // No digit rule here: level 1 of AZERTY's `1` key is `&`.
    assert_eq!(fr.level1_keysym_name(10).as_deref(), Some("ampersand"));
    assert_eq!(fr.level1_keysym_name(47).as_deref(), Some("m"));
    assert_eq!(
        fr.level1_keysym_name(34).as_deref(),
        Some("dead_circumflex")
    );
    let dvorak = keymap("us", "dvorak");
    assert_eq!(dvorak.level1_keysym_name(60).as_deref(), Some("v"));
    assert_eq!(dvorak.level1_keysym_name(47).as_deref(), Some("s"));
}

#[test]
fn a_code_with_no_keysym_has_no_name() {
    assert_eq!(keymap("us", "").level1_keysym_name(1), None);
}

/// A bind's key name is a keysym whatever its spelling: case and xkb's
/// aliases aside, it is the keysym a layout gives at level 1.
#[test]
fn key_names_resolve_to_keysyms_as_hyprland_reads_them() {
    use hyprnux_keylabels::keysym_from_name;
    let apostrophe = keysym_from_name("apostrophe").expect("needs libxkbcommon");
    assert_eq!(keysym_from_name("quoteright"), Some(apostrophe));
    assert_eq!(keysym_from_name("APOSTROPHE"), Some(apostrophe));
    assert_eq!(keysym_from_name("quoteleft"), keysym_from_name("grave"));
    assert_eq!(keysym_from_name("V"), keysym_from_name("v"));
    assert_ne!(keysym_from_name("v"), keysym_from_name("b"));
    assert_eq!(keysym_from_name("no-such-keysym"), None);
    assert_eq!(keysym_from_name("a\0b"), None);
}

/// The keypad table matches xkeyboard-config's own keypad keys: every code of
/// it is a `KP_*` key at level 1 (`KP_End` for the `1` key, whose `KP_1` is
/// level 2), the operators are exactly their keysym, and no other code of the
/// layout gives a `KP_*` keysym: a keypad key the table forgot would show up
/// here. Any layout would do, the table never depends on one.
#[test]
fn the_keypad_table_is_the_keymaps_keypad() {
    use hyprnux_keylabels::{keypad_key, KeypadKey};

    for (layout, variant) in [("us", ""), ("fr", ""), ("us", "dvorak"), ("de", "")] {
        let keymap = keymap(layout, variant);
        for key in KeypadKey::ALL {
            let code = key.code();
            let name = keymap
                .level1_keysym_name(code)
                .unwrap_or_else(|| panic!("{layout}: no keysym on code {code} ({key:?})"));
            assert!(name.starts_with("KP_"), "{layout} code {code}: {name}");
            // The digits are navigation keys at level 1, and the two
            // decimal keys give `KP_Decimal` or `KP_Separator` by layout.
            if key.digit().is_none() && !matches!(key, KeypadKey::Decimal | KeypadKey::Comma) {
                assert_eq!(name, key.keysym_name(), "{layout} code {code}");
            }
        }
        for code in 0..400 {
            let is_kp = keymap
                .level1_keysym_name(code)
                .is_some_and(|name| name.starts_with("KP_"));
            assert_eq!(is_kp, keypad_key(code).is_some(), "{layout} code {code}");
        }
    }
}
