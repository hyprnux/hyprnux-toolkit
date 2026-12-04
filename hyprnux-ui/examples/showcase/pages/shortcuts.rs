//! Shortcuts page — mocks `hyprnux-settings`' « Raccourcis »
//! (keyboard shortcuts) page: a `grouped_list` of `list_row`s, each pairing
//! an action label with a `components::shortcut_field`. FR strings
//! throughout (Settings' own catalog), since this is what that page will
//! actually look like once it exists — not a generic component demo.
//!
//! **Field always, not "keycaps until clicked, then swap to a field"**:
//! `shortcut_field`'s own idle state already renders through
//! `components::keycaps_styled`, so it looks exactly like a static-keycaps
//! row while nothing is recording. Swapping which *widget* backs a row the instant it's clicked
//! (a real `Element`, not just a style change) is exactly the kind of
//! identity change that can lose hover/focus state or read as a layout
//! pop to a user; showing the one, already-idle-identical widget
//! unconditionally costs nothing here and avoids that entirely — the same
//! "no mode switch when the idle and active looks already agree" reasoning
//! `list_row_pressable` already leans on for its own hover/press overlay
//! (a style change on the *same* row, never a different widget).
//!
//! `--keycaps-style 1|2|3` picks the `KeycapsStyle` every row's idle
//! state renders at (`main.rs` reads `self.cli_args.keycaps_style`, same
//! precedence convention as `--number-style`). `--shortcut-recording`
//! starts the first row already recording, for a deterministic capture-mode
//! screenshot with no live click needed (the inhibitor path itself can't be
//! exercised headless).

use std::collections::HashMap;

use iced::widget::{column, row};
use iced::Element;

use hyprnux_ui::appearance::SuperKeyStyle;
use hyprnux_ui::components::{self, KeycapsStyle};
use hyprnux_ui::primitives;
use hyprnux_ui::shortcut::{KeyLabels, Shortcut};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// The FR `KeyLabels` `hyprnux-settings` would build from its own i18n
/// catalog — `hyprnux-ui` ships only the English `Default` (see that
/// type's doc), so a French-language consumer builds one of these itself.
fn fr_labels() -> KeyLabels {
    let named: HashMap<String, String> = [
        ("Return", "Entrée"),
        ("space", "Espace"),
        ("Tab", "Tab"),
        ("Escape", "Échap"),
        ("BackSpace", "Retour arrière"),
        ("Delete", "Suppr"),
        ("Left", "Gauche"),
        ("Right", "Droite"),
        ("Up", "Haut"),
        ("Down", "Bas"),
        ("Home", "Début"),
        ("End", "Fin"),
        ("Prior", "Page préc."),
        ("Next", "Page suiv."),
        ("Print", "Impr. écran"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    // The keys a shortcut binds by physical code
    // (`LAYOUT_DEPENDENT_CODES`): a real page labels them for the user's
    // layout (Settings has hyprnux-keylabels); this demo shows the AZERTY
    // symbol of each, unshifted.
    .chain(
        [
            (10, "&"),
            (11, "é"),
            (12, "\""),
            (13, "'"),
            (14, "("),
            (15, "-"),
            (16, "è"),
            (17, "_"),
            (18, "ç"),
            (19, "à"),
            (20, ")"),
            (21, "="),
            (34, "^"),
            (35, "$"),
            (47, "m"),
            (48, "ù"),
            (49, "²"),
            (51, "*"),
            (59, ";"),
            (60, ":"),
            (61, "!"),
            (94, "<"),
        ]
        .into_iter()
        .map(|(code, label)| (format!("code:{code}"), label.to_string())),
    )
    .collect();

    let xf86: HashMap<String, String> = [
        ("XF86AudioRaiseVolume", "Volume +"),
        ("XF86AudioLowerVolume", "Volume -"),
        ("XF86AudioMute", "Muet"),
        ("XF86MonBrightnessUp", "Luminosité +"),
        ("XF86MonBrightnessDown", "Luminosité -"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();

    KeyLabels {
        super_: "Super".to_string(),
        ctrl: "Ctrl".to_string(),
        alt: "Alt".to_string(),
        shift: "Maj".to_string(),
        named,
        xf86,
    }
}

/// One row's French action label + its default Hyprland bind text — the
/// shape a real "Raccourcis" page reads from its own bind catalog.
fn rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Ouvrir le lanceur", "SUPER + SUPER_L"),
        ("Fermer la fenêtre", "SUPER + C"),
        ("Volume +", "XF86AudioRaiseVolume"),
        ("Capture d'écran", "SUPER + SHIFT + S"),
        // A digit binds by its physical code, labelled for the
        // layout (here AZERTY's `&`).
        ("Aller à l'espace de travail 1", "SUPER + code:10"),
        ("Rejouer le dernier raccourci (debug)", "SUPER + code:24"),
    ]
}

/// Page-local demo state (not this showcase's real config — see
/// `pages::form_controls::FormControlsState`'s identical "page-local demo
/// state" convention). One editable bind text per [`rows`] entry, plus
/// which row (if any) is currently recording.
pub struct ShortcutsState {
    /// Aligned with `rows()`'s indices. An empty string means "unassigned"
    /// (renders `shortcut_field`'s placeholder) — reachable via a row's own
    /// `on_clear`.
    values: Vec<String>,
    /// `Some(i)` while row `i` is recording — this page's own
    /// `shortcut_field`'s controlled `recording` prop, mirrored here the
    /// same way `Popover::open`'s `is_open` lives in its caller. At most
    /// one row records at a time: starting a new row's recording (`on_start`)
    /// overwrites this. The press that starts it is also the old row's
    /// outside press, and when the new row sits above the old one its
    /// `on_start` arrives first — so a `Cancel` only clears this if it comes
    /// from the row still recording (see `shortcut_field`'s module doc).
    recording: Option<usize>,
}

impl ShortcutsState {
    /// `shortcut_recording`: `--shortcut-recording`'s starting value — seeds
    /// row `0` already recording, for a deterministic screenshot with no
    /// live click needed (see this module's doc).
    pub fn new(shortcut_recording: bool) -> Self {
        Self {
            values: rows()
                .into_iter()
                .map(|(_, bind)| bind.to_string())
                .collect(),
            recording: shortcut_recording.then_some(0),
        }
    }
}

pub fn update_shortcut_field(state: &mut ShortcutsState, index: usize, event: ShortcutFieldEvent) {
    match event {
        ShortcutFieldEvent::Start => state.recording = Some(index),
        ShortcutFieldEvent::Captured(shortcut) => {
            if let Some(value) = state.values.get_mut(index) {
                *value = shortcut.to_hyprland();
            }
            state.recording = None;
        }
        ShortcutFieldEvent::Cancel => {
            if state.recording == Some(index) {
                state.recording = None;
            }
        }
        ShortcutFieldEvent::Clear => {
            if let Some(value) = state.values.get_mut(index) {
                value.clear();
            }
            state.recording = None;
        }
    }
}

/// What happened to one row's `shortcut_field` — `main.rs`'s
/// `Message::ShortcutField(usize, ShortcutFieldEvent)` carries this,
/// dispatched to [`update_shortcut_field`] the same "page owns its own pure
/// reducer" shape `pages::fonts::update_text_font_picker` already uses for
/// `OptionPickerEvent`.
#[derive(Debug, Clone)]
pub enum ShortcutFieldEvent {
    Start,
    Captured(Shortcut),
    Cancel,
    Clear,
}

/// The five `superKeyStyle`s side by side, each in the three
/// keycap styles, to compare them. This window's own SUPER
/// follows the cascade, or `--super-key`.
fn super_key_board<'a>(labels: &KeyLabels, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let shortcut = Shortcut::parse("SUPER + SHIFT + T");
    let styles = [
        ("Texte", SuperKeyStyle::Text),
        ("Commande", SuperKeyStyle::Command),
        ("Hyprnux", SuperKeyStyle::Hyprnux),
        ("Tux", SuperKeyStyle::Tux),
        ("Fenêtres", SuperKeyStyle::WindowGlyph),
    ];
    let rows: Vec<Element<'a, Message>> = styles
        .into_iter()
        .map(|(name, super_style)| {
            let caps = row![
                components::keycaps_with_super_style(
                    &shortcut,
                    labels,
                    KeycapsStyle::Raised,
                    super_style,
                    theme
                ),
                components::keycaps_with_super_style(
                    &shortcut,
                    labels,
                    KeycapsStyle::Outlined,
                    super_style,
                    theme
                ),
                components::keycaps_with_super_style(
                    &shortcut,
                    labels,
                    KeycapsStyle::Inline,
                    super_style,
                    theme
                ),
            ]
            .spacing(theme.spacing().lg)
            .align_y(iced::Alignment::Center);
            components::list_row(None, name, None, caps, theme)
        })
        .collect();
    column![
        primitives::caption(
            "superKeyStyle: Text / Command / Hyprnux / Tux / WindowGlyph, each in \
             Raised, Outlined and Inline (components::keycaps_with_super_style).",
            theme,
        ),
        components::grouped_list(rows, theme),
    ]
    .spacing(theme.spacing().sm)
    .into()
}

pub fn view<'a>(
    state: &'a ShortcutsState,
    style: KeycapsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let labels = fr_labels();

    let list_rows: Vec<Element<'a, Message>> = rows()
        .into_iter()
        .enumerate()
        .map(|(i, (title, _default_bind))| {
            let text_value = state.values[i].as_str();
            let shortcut = (!text_value.is_empty()).then(|| Shortcut::parse(text_value));
            let recording = state.recording == Some(i);

            let field = components::shortcut_field_styled(
                shortcut.as_ref(),
                recording,
                &labels,
                "Tapez un raccourci…",
                style,
                Message::ShortcutField(i, ShortcutFieldEvent::Start),
                move |captured| Message::ShortcutField(i, ShortcutFieldEvent::Captured(captured)),
                Message::ShortcutField(i, ShortcutFieldEvent::Cancel),
                Message::ShortcutField(i, ShortcutFieldEvent::Clear),
                theme,
            );
            components::list_row(None, title, None, field, theme)
        })
        .collect();

    column![
        primitives::heading("Raccourcis", primitives::HeadingLevel::Large, theme),
        primitives::caption(
            "components::shortcut_field(Option<&Shortcut>, recording, &KeyLabels, placeholder, \
             on_start, on_captured, on_cancel, on_clear, theme) — click a row to record, Escape \
             cancels, Backspace clears. Idle keycaps style from --keycaps-style 1|2|3; \
             --shortcut-recording starts row 1 already recording. The \
             zwp_keyboard_shortcuts_inhibit_manager_v1 inhibitor this wires up while recording \
             can't be exercised headless.",
            theme,
        ),
        components::grouped_list(list_rows, theme),
        super_key_board(&labels, theme),
        primitives::caption(
            "components::shortcut_field_disabled(Option<&Shortcut>, &KeyLabels, placeholder, theme) \
             | shortcut_field_disabled_styled(.., style, theme) — dimmed frame and keycaps (or the \
             placeholder), no events, no keyboard capture, not a Tab stop. Value, then None.",
            theme,
        ),
        components::grouped_list(
            vec![
                components::list_row(
                    None,
                    "Désactivé (avec raccourci)",
                    None,
                    components::shortcut_field_disabled_styled::<Message>(
                        Some(&Shortcut::parse("SUPER+Q")),
                        &labels,
                        "Tapez un raccourci…",
                        style,
                        theme,
                    ),
                    theme,
                ),
                components::list_row(
                    None,
                    "Désactivé (vide)",
                    None,
                    components::shortcut_field_disabled_styled::<Message>(
                        None,
                        &labels,
                        "Tapez un raccourci…",
                        style,
                        theme,
                    ),
                    theme,
                ),
            ],
            theme,
        ),
    ]
    .spacing(theme.spacing().md)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_cancel_keeps_the_row_that_just_started() {
        // One press on row 0 while row 2 records: row 0's `Start` comes
        // first (tree order), then row 2's outside-press `Cancel`.
        let mut state = ShortcutsState::new(false);
        update_shortcut_field(&mut state, 2, ShortcutFieldEvent::Start);
        update_shortcut_field(&mut state, 0, ShortcutFieldEvent::Start);
        update_shortcut_field(&mut state, 2, ShortcutFieldEvent::Cancel);
        assert_eq!(state.recording, Some(0));

        update_shortcut_field(&mut state, 0, ShortcutFieldEvent::Cancel);
        assert_eq!(state.recording, None);
    }
}
