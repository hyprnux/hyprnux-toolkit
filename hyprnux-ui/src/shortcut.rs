//! `Shortcut` — Hyprland `bind` keybind text, parsed and formatted.
//!
//! Placement rationale (this crate holds no domain logic): this
//! isn't a widget or a token, it's a small text-format parser, in the same
//! category as `appearance.rs` (its own JSON cascade parsing) and
//! `contrast.rs` (a WCAG math engine) — both already sit at crate root
//! rather than under `primitives`/`components`, because they're inputs a
//! *visual* component needs, not visual code themselves. `Shortcut` is
//! exactly that for `components::keycaps`: the crate still draws zero
//! opinions about which key combos exist or what they should do, it only
//! knows how to read/write Hyprland's own text grammar so a caller (e.g.
//! `hyprnux-settings`' "Raccourcis" page) can hand `keycaps` something to
//! render.
//!
//! ## Round-trip contract
//!
//! `Shortcut::parse(s).to_hyprland() == s` for **any** `s`, unconditionally
//! — including malformed input, unknown tokens (`code:24`, `mouse:272`,
//! an XF86 key), irregular spacing (`SUPER+SHIFT+T` vs `SUPER + SHIFT +
//! T`), and the empty string. This isn't a best-effort property tested
//! over a few shapes: a parsed `Shortcut` stores the original text
//! verbatim (`raw`) and `to_hyprland` simply hands it back — token
//! splitting only happens on the side, to classify tokens for display, and
//! never feeds back into `raw`. This is *why* `to_hyprland` can't fail or
//! silently rewrite: it never reconstructs anything, so there's no
//! formatting logic to get wrong on any given input.
//!
//! A `Shortcut` built from a capture instead ([`Shortcut::from_capture`])
//! has no original text to preserve — it *builds* `raw` itself, always in
//! canonical `SUPER, CTRL, ALT, SHIFT` order. See that constructor's doc
//! for the modifier-tap case ("SUPER + SUPER_L").

use std::fmt;

/// One parsed or captured Hyprland bind combo — e.g. `SUPER + SHIFT + T`,
/// `XF86AudioRaiseVolume`, `code:24`, or the modifier-tap spelling `SUPER +
/// SUPER_L`. See the module doc for the round-trip contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    /// The exact text this shortcut formats back to
    /// ([`Shortcut::to_hyprland`]) — either the string [`Shortcut::parse`]
    /// was given, untouched, or the canonical text [`Shortcut::from_capture`]
    /// built.
    raw: String,
    /// `raw` split on `+` and trimmed, in the same order they appeared —
    /// display/classification data only. Never written back into `raw`,
    /// which is what makes the round-trip lossless regardless of what this
    /// field's classification logic does or doesn't recognize.
    tokens: Vec<String>,
}

impl Shortcut {
    /// Parses Hyprland `bind` text. Never fails and never normalizes:
    /// whatever `text` is — a full combo, a bare key, an unknown XF86/code/
    /// mouse token, oddly spaced, even empty — round-trips through
    /// [`to_hyprland`](Self::to_hyprland) unchanged. Splitting on `+` (for
    /// [`tokens`](Self::tokens)/[`modifiers`](Self::modifiers)/
    /// [`key`](Self::key)/[`keys`](Self::keys)) is best-effort display
    /// classification, not reparsing back into `raw`.
    pub fn parse(text: &str) -> Self {
        let tokens = text.split('+').map(|t| t.trim().to_string()).collect();
        Self {
            raw: text.to_string(),
            tokens,
        }
    }

    /// Builds a `Shortcut` from a captured keypress, in canonical `SUPER,
    /// CTRL, ALT, SHIFT` order (Hyprland's own bind-file convention) —
    /// unlike [`parse`](Self::parse), which never reorders. `key` is
    /// whatever the capture resolved the non-modifier key to (a keysym
    /// name, `code:NN`, `mouse:NNN`, an XF86 name — this type doesn't
    /// care).
    ///
    /// **Modifier-alone tap**: Hyprland's own spelling for "the launcher
    /// key was pressed and released with nothing else held" is the
    /// modifier's name followed by its side-specific keysym — `SUPER +
    /// SUPER_L` (or `_R`, or `CTRL_L`/`ALT_L`/`SHIFT_L`…). That's not a
    /// separate constructor: it's this same function, called with exactly
    /// one modifier set and `key` set to that modifier's own side spelling
    /// (e.g. `modifiers.super_ = true`, `key = "SUPER_L"`) — canonical
    /// order already puts the modifier first, so the result is exactly
    /// `SUPER + SUPER_L`. [`is_modifier_tap`](Self::is_modifier_tap) reads
    /// it back.
    pub fn from_capture(modifiers: Modifiers, key: impl Into<String>) -> Self {
        let mut tokens = Vec::with_capacity(5);
        if modifiers.super_ {
            tokens.push(ModifierKey::Super.canonical_name().to_string());
        }
        if modifiers.ctrl {
            tokens.push(ModifierKey::Ctrl.canonical_name().to_string());
        }
        if modifiers.alt {
            tokens.push(ModifierKey::Alt.canonical_name().to_string());
        }
        if modifiers.shift {
            tokens.push(ModifierKey::Shift.canonical_name().to_string());
        }
        tokens.push(key.into());

        Self {
            raw: tokens.join(" + "),
            tokens,
        }
    }

    /// The exact Hyprland bind text — see the module doc's round-trip
    /// contract.
    pub fn to_hyprland(&self) -> String {
        self.raw.clone()
    }

    /// Every token, in original (parsed) or canonical (captured) order,
    /// exactly as spelled — no case changes, no alias resolution. Mostly
    /// for tests/debugging; [`keys`](Self::keys) is what a display
    /// component should read.
    pub fn tokens(&self) -> &[String] {
        &self.tokens
    }

    /// Which of `SUPER`/`CTRL`/`ALT`/`SHIFT` appear among this shortcut's
    /// tokens, alias-aware (`MOD4` counts as `SUPER`, `CONTROL` as `CTRL`)
    /// and case-insensitive. Does not distinguish a modifier-tap's second
    /// token (`SUPER_L`) — that's a side spelling, not the modifier name
    /// itself, so it never matches here; see [`is_modifier_tap`](Self::is_modifier_tap).
    pub fn modifiers(&self) -> Modifiers {
        let mut out = Modifiers::default();
        for token in &self.tokens {
            match classify_modifier(token) {
                Some(ModifierKey::Super) => out.super_ = true,
                Some(ModifierKey::Ctrl) => out.ctrl = true,
                Some(ModifierKey::Alt) => out.alt = true,
                Some(ModifierKey::Shift) => out.shift = true,
                None => {}
            }
        }
        out
    }

    /// The final token, if it isn't itself a bare modifier name — Hyprland
    /// binds always end in the actual key, so this is `None` only for
    /// malformed/empty input (a modifier-tap's `SUPER_L` *is* returned
    /// here: it's a side spelling, not one of the four bare modifier
    /// names `modifiers()` recognizes).
    pub fn key(&self) -> Option<&str> {
        self.tokens
            .last()
            .filter(|t| classify_modifier(t).is_none())
            .map(String::as_str)
    }

    /// `true` for the modifier-tap spelling (`SUPER + SUPER_L`, `CTRL +
    /// CTRL_R`…) — see [`from_capture`](Self::from_capture)'s doc.
    /// Exactly two tokens, the first a bare modifier name, the second that
    /// same name (alias-insensitively) with a `_L`/`_R` suffix.
    pub fn is_modifier_tap(&self) -> bool {
        matches!(self.keys()[..], [Key::Modifier(_)])
    }

    /// The ordered sequence of visual keycaps this shortcut renders as —
    /// what [`components::keycaps`](fn@crate::components::keycaps) iterates.
    /// One entry per token, each classified as a bare
    /// [`ModifierKey`](Key::Modifier) or left as the raw
    /// [`Key::Named`] token for the caller's [`KeyLabels`] to look up —
    /// **except** the modifier-tap shape (see
    /// [`from_capture`](Self::from_capture)), which collapses to a single
    /// `Modifier` entry: showing both "Super" and "Super_L" as two caps
    /// for a one-key tap would be exactly the "no other key" case this
    /// spelling exists to describe.
    pub fn keys(&self) -> Vec<Key<'_>> {
        if let [first, second] = self.tokens.as_slice() {
            if let Some(m) = classify_modifier(first) {
                if modifier_side_of(second).is_some_and(|prefix| prefix.eq_ignore_ascii_case(first))
                {
                    return vec![Key::Modifier(m)];
                }
            }
        }

        self.tokens
            .iter()
            .map(|t| match classify_modifier(t) {
                Some(m) => Key::Modifier(m),
                None => Key::Named(t.as_str()),
            })
            .collect()
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

/// A captured modifier set — independent of order, unlike [`Shortcut`]'s
/// own token list. `Default` is "no modifiers held".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub super_: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// One of Hyprland's four bind modifiers, alias-resolved (see
/// [`classify_modifier`]). `CAPS`/`MOD2`/`MOD3`/`MOD5` exist in Hyprland's
/// own grammar too but are out of scope (SUPER/CTRL/ALT/SHIFT only) — an
/// unrecognized modifier token is left as a plain [`Key::Named`] rather
/// than misclassified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModifierKey {
    Super,
    Ctrl,
    Alt,
    Shift,
}

impl ModifierKey {
    /// The spelling [`Shortcut::from_capture`] emits — Hyprland's own
    /// canonical form, not an alias.
    fn canonical_name(self) -> &'static str {
        match self {
            Self::Super => "SUPER",
            Self::Ctrl => "CTRL",
            Self::Alt => "ALT",
            Self::Shift => "SHIFT",
        }
    }
}

/// One visual keycap's classification — see [`Shortcut::keys`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    Modifier(ModifierKey),
    /// The raw token exactly as it appeared/was captured — a named key
    /// (`Return`), an XF86 key, `code:NN`, `mouse:NNN`, or anything else
    /// [`KeyLabels`] doesn't recognize. The caller's [`KeyLabels`] decides
    /// whether it gets a translated label or shows raw.
    Named(&'a str),
}

/// Recognizes a bare modifier name, alias- and case-insensitive —
/// `SUPER`/`MOD4`, `CTRL`/`CONTROL`, `ALT`, `SHIFT` (aliases per Hyprland's
/// own bind-flag grammar). A modifier-tap's side spelling (`SUPER_L`) is
/// *not* recognized here — see [`modifier_side_of`].
fn classify_modifier(token: &str) -> Option<ModifierKey> {
    if token.eq_ignore_ascii_case("SUPER") || token.eq_ignore_ascii_case("MOD4") {
        Some(ModifierKey::Super)
    } else if token.eq_ignore_ascii_case("CTRL") || token.eq_ignore_ascii_case("CONTROL") {
        Some(ModifierKey::Ctrl)
    } else if token.eq_ignore_ascii_case("ALT") {
        Some(ModifierKey::Alt)
    } else if token.eq_ignore_ascii_case("SHIFT") {
        Some(ModifierKey::Shift)
    } else {
        None
    }
}

/// If `token` ends in `_L`/`_R` (case-insensitive — a modifier-tap's side
/// spelling, e.g. `SUPER_L`), returns the prefix before that suffix
/// (`SUPER`) for the caller to compare against the modifier name it
/// follows. `None` for anything else, including a token too short to carry
/// the suffix at all.
fn modifier_side_of(token: &str) -> Option<&str> {
    if token.len() <= 2 {
        return None;
    }
    let (prefix, suffix) = token.split_at(token.len() - 2);
    (suffix.eq_ignore_ascii_case("_L") || suffix.eq_ignore_ascii_case("_R")).then_some(prefix)
}

/// Caller-supplied translated display names for a [`Shortcut`]'s keycaps —
/// this crate has no i18n of its own (CONTRIBUTING.md, "No user-facing English
/// in a built-in"), so every user-visible string here comes from the app (e.g.
/// `hyprnux-settings`' own FR/EN catalog). [`Default`] gives an English
/// set so the showcase and tests have something to render without owning
/// a translation catalog themselves.
///
/// Lookups are exact-string (`named`/`xf86` are keyed by the token exactly
/// as it appears in Hyprland bind text, not case-folded) — the caller
/// builds these maps from the same spellings its own binds use, so an
/// exact match is the correct contract, not a limitation to work around
/// here. A token with no entry falls back to its own raw spelling (F1–F24
/// are expected to hit this fallback, as they read fine raw, and so does a
/// config's unusual key spelling this crate wasn't handed a label for).
#[derive(Debug, Clone)]
pub struct KeyLabels {
    pub super_: String,
    pub ctrl: String,
    pub alt: String,
    pub shift: String,
    /// Named keys — `Return`/`space`/`Tab`/`Escape`/`BackSpace`/`Delete`/
    /// `Left`/`Right`/`Up`/`Down`/`Home`/`End`/`Prior`/`Next`/`Print`, the
    /// XKB keysym spellings a Hyprland bind's key field commonly uses for
    /// these — see [`Default`]'s exact set. F1–F24 have no entry by
    /// design: their raw spelling already reads as a label.
    pub named: std::collections::HashMap<String, String>,
    /// XF86 multimedia keys (`XF86AudioRaiseVolume`, `XF86MonBrightnessUp`…)
    /// — optional, separate from `named` only so a caller that has no
    /// XF86 catalog yet can leave this empty without touching `named`'s
    /// keys.
    pub xf86: std::collections::HashMap<String, String>,
}

impl KeyLabels {
    /// The translated name for a bare modifier, per [`ModifierKey`].
    pub fn modifier(&self, key: ModifierKey) -> &str {
        match key {
            ModifierKey::Super => &self.super_,
            ModifierKey::Ctrl => &self.ctrl,
            ModifierKey::Alt => &self.alt,
            ModifierKey::Shift => &self.shift,
        }
    }

    /// The translated label for a non-modifier token — `named` first, then
    /// `xf86`, `None` (raw fallback) if neither has it.
    pub fn named(&self, token: &str) -> Option<&str> {
        self.named
            .get(token)
            .or_else(|| self.xf86.get(token))
            .map(String::as_str)
    }

    /// The label a keycap should render for one classified [`Key`] — never
    /// fails: a [`Key::Named`] with no entry falls back to its own raw
    /// spelling.
    pub fn label_for(&self, key: Key<'_>) -> String {
        match key {
            Key::Modifier(m) => self.modifier(m).to_string(),
            Key::Named(token) => self.named(token).unwrap_or(token).to_string(),
        }
    }
}

impl Default for KeyLabels {
    fn default() -> Self {
        let named = [
            ("Return", "Enter"),
            ("space", "Space"),
            ("Tab", "Tab"),
            ("Escape", "Escape"),
            ("BackSpace", "Backspace"),
            ("Delete", "Delete"),
            ("Left", "Left"),
            ("Right", "Right"),
            ("Up", "Up"),
            ("Down", "Down"),
            ("Home", "Home"),
            ("End", "End"),
            ("Prior", "Page Up"),
            ("Next", "Page Down"),
            ("Print", "Print"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let xf86 = [
            ("XF86AudioRaiseVolume", "Volume +"),
            ("XF86AudioLowerVolume", "Volume -"),
            ("XF86AudioMute", "Mute"),
            ("XF86MonBrightnessUp", "Brightness +"),
            ("XF86MonBrightnessDown", "Brightness -"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        Self {
            super_: "Super".to_string(),
            ctrl: "Ctrl".to_string(),
            alt: "Alt".to_string(),
            shift: "Shift".to_string(),
            named,
            xf86,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- Round trip: any string, byte for byte --

    #[test]
    fn round_trip_basic_combo() {
        let s = "SUPER + SHIFT + T";
        assert_eq!(Shortcut::parse(s).to_hyprland(), s);
    }

    #[test]
    fn round_trip_no_spaces() {
        let s = "SUPER+SHIFT+T";
        assert_eq!(Shortcut::parse(s).to_hyprland(), s);
    }

    #[test]
    fn round_trip_irregular_spacing() {
        for s in ["SUPER  +  SHIFT+T", " SUPER + T", "SUPER +T", "SUPER+ T"] {
            assert_eq!(Shortcut::parse(s).to_hyprland(), s, "input: {s:?}");
        }
    }

    #[test]
    fn round_trip_unknown_tokens_kept_verbatim() {
        for s in [
            "code:24",
            "SUPER + code:24",
            "XF86AudioRaiseVolume",
            "XF86MonBrightnessUp",
            "mouse:272",
            "SUPER + mouse:272",
            "SUPER_L",
        ] {
            assert_eq!(Shortcut::parse(s).to_hyprland(), s, "input: {s:?}");
        }
    }

    #[test]
    fn round_trip_empty_and_degenerate() {
        for s in ["", "+", "SUPER +", "+ T", "SUPER + + T"] {
            assert_eq!(Shortcut::parse(s).to_hyprland(), s, "input: {s:?}");
        }
    }

    #[test]
    fn round_trip_duplicate_modifiers() {
        // Malformed/hand-edited input repeating a modifier — `raw` is
        // stored verbatim regardless, so this round-trips like any other
        // string; `tokens()` also keeps the duplicate rather than
        // deduplicating it.
        let s = "SUPER + SUPER + T";
        let shortcut = Shortcut::parse(s);
        assert_eq!(shortcut.to_hyprland(), s);
        assert_eq!(shortcut.tokens(), &["SUPER", "SUPER", "T"]);
    }

    #[test]
    fn round_trip_preserves_original_token_order() {
        // Hyprland text doesn't have to list modifiers SUPER/CTRL/ALT/SHIFT
        // — a hand-edited config could write them in any order. `parse`
        // must not silently canonicalize this.
        let s = "SHIFT + SUPER + T";
        let shortcut = Shortcut::parse(s);
        assert_eq!(shortcut.to_hyprland(), s);
        assert_eq!(shortcut.tokens(), &["SHIFT", "SUPER", "T"]);
    }

    // -- Captured shortcuts: canonical order --

    #[test]
    fn captured_orders_modifiers_canonically() {
        let shortcut = Shortcut::from_capture(
            Modifiers {
                shift: true,
                super_: true,
                ..Default::default()
            },
            "T",
        );
        assert_eq!(shortcut.to_hyprland(), "SUPER + SHIFT + T");
    }

    #[test]
    fn captured_all_modifiers_canonical_order() {
        let shortcut = Shortcut::from_capture(
            Modifiers {
                super_: true,
                ctrl: true,
                alt: true,
                shift: true,
            },
            "T",
        );
        assert_eq!(shortcut.to_hyprland(), "SUPER + CTRL + ALT + SHIFT + T");
    }

    #[test]
    fn captured_no_modifiers_is_bare_key() {
        let shortcut = Shortcut::from_capture(Modifiers::default(), "F5");
        assert_eq!(shortcut.to_hyprland(), "F5");
        assert_eq!(shortcut.modifiers(), Modifiers::default());
        assert_eq!(shortcut.key(), Some("F5"));
    }

    // -- Modifier-alone (tap) --

    #[test]
    fn modifier_tap_from_parse() {
        let shortcut = Shortcut::parse("SUPER + SUPER_L");
        assert!(shortcut.is_modifier_tap());
        assert_eq!(shortcut.keys(), vec![Key::Modifier(ModifierKey::Super)]);
    }

    #[test]
    fn modifier_tap_right_side() {
        assert!(Shortcut::parse("CTRL + CTRL_R").is_modifier_tap());
        assert!(Shortcut::parse("ALT + ALT_L").is_modifier_tap());
        assert!(Shortcut::parse("SHIFT + SHIFT_R").is_modifier_tap());
    }

    #[test]
    fn modifier_tap_from_capture() {
        let shortcut = Shortcut::from_capture(
            Modifiers {
                super_: true,
                ..Default::default()
            },
            "SUPER_L",
        );
        assert_eq!(shortcut.to_hyprland(), "SUPER + SUPER_L");
        assert!(shortcut.is_modifier_tap());
    }

    #[test]
    fn non_tap_two_token_combo_is_not_collapsed() {
        // Two tokens alone doesn't mean a tap — only modifier-name +
        // matching side spelling does.
        let shortcut = Shortcut::parse("SUPER + T");
        assert!(!shortcut.is_modifier_tap());
        assert_eq!(
            shortcut.keys(),
            vec![Key::Modifier(ModifierKey::Super), Key::Named("T")]
        );
    }

    #[test]
    fn mismatched_side_is_not_a_tap() {
        // Malformed/unusual input: side suffix doesn't match the modifier
        // it follows — never collapse.
        let shortcut = Shortcut::parse("SUPER + CTRL_L");
        assert!(!shortcut.is_modifier_tap());
        assert_eq!(shortcut.keys().len(), 2);
    }

    // -- Alias recognition --

    #[test]
    fn recognizes_mod4_as_super() {
        let shortcut = Shortcut::parse("MOD4 + T");
        assert!(shortcut.modifiers().super_);
        assert_eq!(shortcut.tokens(), &["MOD4", "T"]);
        // Alias spelling is preserved verbatim, never rewritten to SUPER.
        assert_eq!(shortcut.to_hyprland(), "MOD4 + T");
    }

    #[test]
    fn recognizes_control_as_ctrl() {
        let shortcut = Shortcut::parse("CONTROL + C");
        assert!(shortcut.modifiers().ctrl);
        assert_eq!(shortcut.to_hyprland(), "CONTROL + C");
    }

    #[test]
    fn modifier_classification_is_case_insensitive() {
        let shortcut = Shortcut::parse("super + shift + t");
        let mods = shortcut.modifiers();
        assert!(mods.super_ && mods.shift);
        assert_eq!(shortcut.to_hyprland(), "super + shift + t");
    }

    // -- `keys()` classification for display --

    #[test]
    fn keys_classifies_named_key() {
        let shortcut = Shortcut::parse("SUPER + SHIFT + S");
        assert_eq!(
            shortcut.keys(),
            vec![
                Key::Modifier(ModifierKey::Super),
                Key::Modifier(ModifierKey::Shift),
                Key::Named("S"),
            ]
        );
    }

    #[test]
    fn keys_keeps_unknown_token_named() {
        let shortcut = Shortcut::parse("SUPER + XF86AudioRaiseVolume");
        assert_eq!(
            shortcut.keys(),
            vec![
                Key::Modifier(ModifierKey::Super),
                Key::Named("XF86AudioRaiseVolume"),
            ]
        );
    }

    #[test]
    fn bare_xf86_key_has_no_modifiers() {
        let shortcut = Shortcut::parse("XF86AudioRaiseVolume");
        assert_eq!(shortcut.modifiers(), Modifiers::default());
        assert_eq!(shortcut.keys(), vec![Key::Named("XF86AudioRaiseVolume")]);
    }

    // -- KeyLabels --

    #[test]
    fn default_labels_cover_modifiers() {
        let labels = KeyLabels::default();
        assert_eq!(labels.modifier(ModifierKey::Super), "Super");
        assert_eq!(labels.modifier(ModifierKey::Ctrl), "Ctrl");
        assert_eq!(labels.modifier(ModifierKey::Alt), "Alt");
        assert_eq!(labels.modifier(ModifierKey::Shift), "Shift");
    }

    #[test]
    fn default_labels_named_key_lookup() {
        let labels = KeyLabels::default();
        assert_eq!(labels.named("Return"), Some("Enter"));
        assert_eq!(labels.named("space"), Some("Space"));
    }

    #[test]
    fn default_labels_xf86_lookup() {
        let labels = KeyLabels::default();
        assert_eq!(labels.named("XF86AudioRaiseVolume"), Some("Volume +"));
    }

    #[test]
    fn unknown_token_falls_back_to_raw() {
        let labels = KeyLabels::default();
        assert_eq!(labels.named("F13"), None);
        assert_eq!(labels.label_for(Key::Named("F13")), "F13");
        assert_eq!(labels.label_for(Key::Named("code:24")), "code:24");
    }

    #[test]
    fn label_for_modifier_alone_shortcut_shows_only_modifier() {
        let shortcut = Shortcut::parse("SUPER + SUPER_L");
        let labels = KeyLabels::default();
        let rendered: Vec<String> = shortcut
            .keys()
            .into_iter()
            .map(|k| labels.label_for(k))
            .collect();
        assert_eq!(rendered, vec!["Super"]);
    }
}
