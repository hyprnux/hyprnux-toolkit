//! What the keys of the main block print, alone and with Shift, in a few
//! layouts, as a keycap shows them. These need libxkbcommon and
//! xkeyboard-config installed; without them they fail, saying so.

use hyprnux_keylabels::{Error, Glyph, KbNames, Keycap, Keymap};

fn keymap(layout: &str, variant: &str) -> Keymap {
    let names = KbNames::new(layout, variant, "pc105", "");
    match Keymap::new(&names) {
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

/// A glyph written as on a keycap: a trailing `*` marks a dead key.
fn glyph(written: &str) -> Option<Glyph> {
    match written {
        "" => None,
        dead if dead.len() > 1 && dead.ends_with('*') => Some(Glyph {
            text: dead.trim_end_matches('*').to_string(),
            dead: true,
        }),
        typed => Some(Glyph {
            text: typed.to_string(),
            dead: false,
        }),
    }
}

/// Checks each `(code, base, shifted)` of `layout(variant)`.
fn assert_caps(layout: &str, variant: &str, expected: &[(u32, &str, &str)]) {
    let keymap = keymap(layout, variant);
    let mismatches: Vec<String> = expected
        .iter()
        .filter_map(|&(code, base, shifted)| {
            let want = Keycap {
                base: glyph(base),
                shifted: glyph(shifted),
            };
            let got = keymap.keycap(code);
            (got != want).then(|| format!("code {code}: want {want:?}, got {got:?}"))
        })
        .collect();
    assert!(
        mismatches.is_empty(),
        "{layout}({variant}): {}",
        mismatches.join("; ")
    );
}

#[test]
fn us() {
    assert_caps(
        "us",
        "",
        &[
            (24, "Q", ""),
            (25, "W", ""),
            (38, "A", ""),
            (52, "Z", ""),
            (10, "1", "!"),
            (49, "`", "~"),
            (61, "/", "?"),
        ],
    );
}

#[test]
fn fr_swaps_a_q_z_w_and_puts_the_digits_under_shift() {
    assert_caps(
        "fr",
        "",
        &[
            (24, "A", ""),
            (25, "Z", ""),
            (38, "Q", ""),
            (52, "W", ""),
            (47, "M", ""),
            (10, "&", "1"),
            (11, "é", "2"),
            (34, "^*", "¨*"),
            (61, "!", "§"),
            (94, "<", ">"),
        ],
    );
    assert_eq!(keymap("fr", "").keycap(49).base, glyph("²"));
}

#[test]
fn de_nodeadkeys_types_its_accents_at_once() {
    assert_caps(
        "de",
        "nodeadkeys",
        &[
            (29, "Z", ""),
            (52, "Y", ""),
            (20, "ß", "?"),
            (21, "´", "`"),
            (49, "^", "°"),
            (34, "Ü", ""),
        ],
    );
}

#[test]
fn de_has_dead_accents() {
    assert_caps("de", "", &[(21, "´*", "`*"), (49, "^*", "°")]);
}

#[test]
fn us_intl_has_dead_keys_under_the_quotes() {
    assert_caps(
        "us",
        "intl",
        &[
            (24, "Q", ""),
            (48, "´*", "¨*"),
            (49, "`*", "~*"),
            (15, "6", "^*"),
            (10, "1", "!"),
        ],
    );
}

/// Vietnamese's number row types its tone marks as combining characters
/// (not dead keys), each shown on a dotted circle.
#[test]
fn vn_number_row_shows_its_tone_marks_on_a_dotted_circle() {
    assert_caps(
        "vn",
        "",
        &[
            (10, "Ă", ""),
            (13, "Ô", ""),
            (14, "\u{25cc}\u{300}", "%"),
            (15, "\u{25cc}\u{309}", "^"),
            (16, "\u{25cc}\u{303}", "&"),
            (17, "\u{25cc}\u{301}", "*"),
            (18, "\u{25cc}\u{323}", "("),
            (19, "Đ", ""),
            (21, "₫", "+"),
        ],
    );
}

/// vn(us) has dead keys hyprnux-keylabels' spacing table lacks (the hook
/// and the dot below): each shows its accent on a dotted circle, marked
/// dead.
#[test]
fn vn_us_dead_hook_and_dot_below_show_marked() {
    assert_caps(
        "vn",
        "us",
        &[
            (49, "`*", "~*"),
            (48, "´*", "\""),
            (60, "\u{25cc}\u{323}*", ">"),
            (61, "\u{25cc}\u{309}*", "?"),
        ],
    );
}

#[test]
fn every_key_of_the_main_block_compiles_in_these_layouts() {
    for (layout, variant) in [("us", ""), ("fr", ""), ("de", "nodeadkeys"), ("us", "intl")] {
        let keymap = keymap(layout, variant);
        for code in (10..=21).chain(24..=35).chain(38..=49).chain(51..=61) {
            assert!(
                keymap.keycap(code).base.is_some(),
                "{layout}({variant}) code {code}"
            );
        }
        // Return and the left Shift print nothing.
        assert_eq!(keymap.keycap(36), Keycap::default());
        assert_eq!(keymap.keycap(50), Keycap::default());
    }
}
