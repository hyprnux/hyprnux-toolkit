---
title: "hyprnux-keylabels"
audience: contributor
---

# hyprnux-keylabels

Hyprnux binds the digits and punctuation of the main keyboard block by
physical key (`SUPER + code:61`), so the shortcuts work in every layout. This
library turns such a `code:NN` back into what the key prints in the layout
Hyprland binds by: `/` in US, `!` in French AZERTY.

It never runs a process. The caller runs `hyprctl` and passes the answers
in:

```rust
use hyprnux_keylabels::{labels, trusted_names, HyprlandAnswers, Keymap, LAYOUT_DEPENDENT_CODES};

// The output of `hyprctl getoption input:kb_layout -j` (and the five other
// options), and of `hyprctl devices -j`.
let answers = HyprlandAnswers { kb_layout: &layout, kb_variant: &variant, kb_model: &model,
    kb_options: &options, kb_file: &file, kb_rules: &rules, devices: &devices };
let Some(names) = trusted_names(&answers)? else {
    return Ok(None); // a keymap file, other rules, or a keyboard of its own: keep code:NN
};
let keymap = Keymap::new(&names)?;

assert_eq!(keymap.label(61), "!"); // with kb_layout = "fr"
let all = labels(&keymap, LAYOUT_DEPENDENT_CODES); // { 10: "1", …, 94: "<" }
```

`keymap.level1_keysym_name(code)` gives the key name a bind must use to
fire on that key in this layout (`v` for code 60 in Dvorak, `ampersand` for
code 10 in AZERTY), to tell when a `code:NN` bind and a named one share a key.

`keymap.keycap(code)` gives what a key prints alone and with Shift, as a
keycap of a real keyboard shows it, to draw a keyboard: AZERTY's first key is
`&` with `1` shifted, a letter shows once in upper case (`A`), and a dead key's
accent is marked as one (`Glyph { text: "^", dead: true }`); an accent with no
spacing character (`dead_hook`), and a combining accent a key types itself
(Vietnamese's number row), show on a dotted circle (`◌̉`).

The keypad keys (`code:79`…`code:90`, and the rest of the keypad) are bound
by code too, but they are the same key in every layout, so they need no
keymap: `keypad_key(87)` is `Some(KeypadKey::Digit1)`, from a fixed table
(`KeypadKey::ALL` lists every key, `key.code()` gives its code). The
crate gives the key, not its words (it has no translations): the caller says
« Pavé 1 » or "Keypad 1" itself.

Only the first layout and variant count (Hyprland matches binds against the
first layout); an empty layout is `us`. A digit at level 1 or 2 is shown as
the digit (AZERTY's `&` key reads `1`), a dead key as its spacing character
(`^`), and a letter in upper case. The crate docs give the full rule.

libxkbcommon is loaded at run time; without it, `Keymap::new` returns an
error. The tests need libxkbcommon and xkeyboard-config installed:

```bash
cargo test
```
