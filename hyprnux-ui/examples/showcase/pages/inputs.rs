use iced::widget::column;
use iced::Element;

use hyprnux_ui::components;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::{ButtonVariant, HyprnuxTheme};

use crate::Message;

/// Shared between this page's own `page_with` frame (`main.rs::view`) and
/// `scroll_anchor_section`'s demo button — same convention as
/// `liquid_glass::backdrop_scroll_id`.
pub fn scroll_id() -> iced::widget::Id {
    iced::widget::Id::new("inputs-page-scroll")
}

/// The id of the search field the page's focus button moves focus to.
pub fn search_field_id() -> iced::widget::Id {
    iced::widget::Id::new("inputs-search-field")
}

pub fn view<'a>(
    (text_value, path_value): (&str, &str),
    search: (&str, Option<primitives::SearchFieldKey>),
    password_value: &str,
    password_revealed: bool,
    editors: (
        &'a iced::widget::text_editor::Content,
        &'a iced::widget::text_editor::Content,
        &'a iced::widget::text_editor::Content,
    ),
    secrets: &'a SecretDemo,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        scroll_anchor_section(theme),
        text_field_section(text_value, theme),
        text_field_cut_section(path_value, theme),
        validated_text_field_section(theme),
        text_area_section(theme),
        text_editor_section(editors, theme),
        search_section(search.0, theme),
        search_with_id_section(search.0, search.1, theme),
        password_section(password_value, password_revealed, theme),
        secret_field_section(secrets, theme),
        states_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// Demos `components::PageOptions::id` (this page itself is a `page_with`
/// page with `id: Some(scroll_id())`, from `main.rs`): a scrollable id lets
/// a caller scroll an inline control below the fold into view (e.g. a
/// validation error deep in a settings form) without a live drag. The id
/// works the same whatever the page's other options; this button scrolls
/// the one real frame the showcase has, its own.
fn scroll_anchor_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Page Scrollable Id",
        column![
            primitives::button(
                "Scroll to Password Field section",
                ButtonVariant::Secondary,
                Message::ScrollToInputsPasswordSection,
                theme,
            ),
            primitives::caption(
                "This whole page is components::page_with(.., PageOptions { id: Some(inputs::scroll_id()), .. }, theme) — the button above issues iced::widget::operation::scroll_to(inputs::scroll_id(), ..) to bring the Password Field section into view.",
                theme,
            ),
            primitives::caption(
                "PageOptions { id: Some(id), .. } gives any page_with page its scrollable id, wide or not, with or without actions and drag",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn states_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "States",
        column![
            primitives::text_field_disabled("Disabled field", "", theme),
            primitives::caption(
                "text_field_disabled(placeholder, value, theme) — Status::Disabled (text_disabled, dimmed fill). Hover/focus (border_emphasis / 2px border_focus) can only be seen live.",
                theme
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// A path cut in the middle while the field has no focus, whole
/// while it is edited.
fn text_field_cut_section<'a>(value: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Text Field (cut)",
        column![
            iced::widget::container(primitives::text_field_cut(
                "Folder",
                value,
                primitives::Cut::Middle,
                Message::PathFieldChanged,
                theme,
            ))
            .width(320.0),
            primitives::caption(
                "text_field_cut(placeholder, value, Cut::Middle, on_change, theme) — cut while it has no focus, whole while edited; a click lands on the same letters",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn text_field_section<'a>(value: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Text Field",
        column![
            primitives::text_field(
                "Type something here...",
                value,
                Message::TextFieldChanged,
                theme,
            ),
            primitives::caption("text_field(placeholder, value, on_change, theme)", theme,),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `text_field_validated` — additive sibling of `text_field` with
/// Enter-to-submit and an `invalid` error state (border/tint). Kept as a
/// separate primitive rather than added to `text_field` itself, since
/// `text_field`'s existing signature is depended on directly by
/// `hyprnux-settings` — see the primitive's own doc comment.
fn validated_text_field_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Text Field (validated)",
        column![
            primitives::text_field_validated(
                "Network name (SSID)...",
                "",
                Message::TextFieldChanged,
                Some(Message::Noop),
                false,
                theme,
            ),
            primitives::caption("Normal — on_submit fires on Enter.", theme),
            primitives::text_field_validated(
                "Network name (SSID)...",
                "",
                Message::TextFieldChanged,
                None,
                true,
                theme,
            ),
            primitives::caption(
                "invalid: true — danger border + a faint danger tint.",
                theme
            ),
            primitives::caption(
                "text_field_validated(placeholder, value, on_change, on_submit, invalid, theme)",
                theme,
            ),
            primitives::caption(
                "One frame only: a bare text_input with no icon or button attached.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn text_area_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Text Area",
        column![
            primitives::text_area("Multi-line input...", "", Message::TextFieldChanged, theme,),
            primitives::caption("text_area(placeholder, value, on_change, theme)", theme,),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `text_editor_field`: a real multi-line editor, in
/// `text_field`'s style — normal, invalid, disabled.
fn text_editor_section<'a>(
    (editor, invalid, disabled): (
        &'a iced::widget::text_editor::Content,
        &'a iced::widget::text_editor::Content,
        &'a iced::widget::text_editor::Content,
    ),
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    components::section(
        "Multi-line Editor",
        column![
            primitives::text_editor_field(
                editor,
                "Sign-in notice…",
                4,
                Message::EditorAction,
                false,
                theme,
            ),
            primitives::text_editor_field(
                invalid,
                "Too long…",
                2,
                Message::EditorInvalidAction,
                true,
                theme,
            ),
            primitives::text_editor_field_disabled(disabled, "Sign-in notice…", 2, theme),
            primitives::caption(
                "text_editor_field(content, placeholder, lines_visible, on_action, invalid, theme) | \
                 text_editor_field_disabled(..) — text_field's style, lines_visible tall then \
                 scrolls, line breaks kept; normal, invalid, disabled",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// A single frame: the icon and clear button are layered on top of one
/// `Length::Fill` `text_input` via `Stack`, not set beside it in a second,
/// separately-bordered surface (a frame within a frame). This is
/// `password_field`'s construction — see
/// `primitives::input::search_field`'s doc), so only that one reactive
/// frame is ever drawn. Type something to see the clear button appear
/// inside the same frame, flush with its trailing edge.
fn search_section<'a>(value: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Search Field",
        column![
            primitives::search_field(
                "Search...",
                value,
                Message::SearchFieldChanged,
                Message::ClearSearch,
                theme,
            ),
            primitives::caption(
                "search_field(placeholder, value, on_change, on_clear, theme) — single frame: icon + clear button stacked on the text_input itself, never a second wrapping border.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `search_field_with_keys`: the button gives the field focus through
/// `focus_search_field`, as a `/` or Ctrl+K shortcut would, and the caption
/// shows the last of Up, Down, Escape and Enter the field reported while
/// focused.
/// Escape is taken here, so the field keeps its focus.
fn search_with_id_section<'a>(
    value: &str,
    last_key: Option<primitives::SearchFieldKey>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let last_key = match last_key {
        None => "Last key: none yet",
        Some(primitives::SearchFieldKey::Up) => "Last key: Up",
        Some(primitives::SearchFieldKey::Down) => "Last key: Down",
        Some(primitives::SearchFieldKey::Escape) => "Last key: Escape",
        Some(primitives::SearchFieldKey::Enter) => "Last key: Enter",
    };
    components::section(
        "Search Field With Id",
        column![
            primitives::search_field_with_keys(
                "Search apps...",
                value,
                Message::SearchFieldChanged,
                Message::ClearSearch,
                search_field_id(),
                |key| Some(Message::SearchFieldKey(key)),
                theme,
            ),
            primitives::button(
                "Focus the search field",
                ButtonVariant::Secondary,
                Message::FocusSearchField,
                theme,
            ),
            primitives::caption(last_key, theme),
            primitives::caption(
                "search_field_with_keys(.., id, on_key, theme) and focus_search_field(id): the app moves focus to the field; Up, Down, Escape and Enter reach on_key while it has focus.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// `password_field` — show/hide eye toggle (real, live-toggling here),
/// Enter-to-submit and an `invalid` state, plus its `_disabled` sibling.
/// `revealed`/`on_toggle` is a controlled-component pair (see the
/// primitive's own doc comment): this page owns `password_revealed` and
/// flips it on `PasswordRevealToggled`.
/// The Secret Field section's inputs: what the app keeps for each field.
pub struct SecretDemo {
    pub empty: primitives::SecretInput,
    pub typed: primitives::SecretInput,
    pub invalid: primitives::SecretInput,
    pub disabled: primitives::SecretInput,
    pub revealed: bool,
    /// The last keystroke was refused: the input is full.
    pub full: bool,
}

impl SecretDemo {
    pub fn new() -> Self {
        let filled = || {
            let input = primitives::SecretInput::new(64);
            input.set(b"correct horse");
            input
        };
        Self {
            empty: primitives::SecretInput::new(16),
            typed: filled(),
            invalid: filled(),
            disabled: filled(),
            revealed: false,
            full: false,
        }
    }
}

fn secret_field_section<'a>(demo: &'a SecretDemo, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let field = |input: &'a primitives::SecretInput, options| {
        primitives::secret_field(input, options, Message::SecretEdited, None, theme)
    };
    let full_note = if demo.full {
        "Too long: this one holds 16 bytes."
    } else {
        "No eye: the prompter's field. 16 bytes at most; type past it."
    };
    components::section(
        "Secret Field",
        column![
            field(
                &demo.empty,
                primitives::SecretFieldOptions {
                    placeholder: "Keyring password",
                    on_full: Some(Message::SecretFull),
                    ..Default::default()
                },
            ),
            primitives::caption(full_note, theme),
            field(
                &demo.typed,
                primitives::SecretFieldOptions {
                    reveal: Some(primitives::Reveal {
                        revealed: demo.revealed,
                        label: if demo.revealed { "Hide" } else { "Show" }.to_string(),
                        on_toggle: Message::SecretRevealToggled,
                    }),
                    ..Default::default()
                },
            ),
            primitives::caption("With an eye; revealed, its text goes through iced's layout buffers.", theme),
            field(
                &demo.invalid,
                primitives::SecretFieldOptions {
                    invalid: true,
                    ..Default::default()
                },
            ),
            field(
                &demo.disabled,
                primitives::SecretFieldOptions {
                    disabled: true,
                    ..Default::default()
                },
            ),
            primitives::caption(
                "secret_field(&SecretInput, SecretFieldOptions { reveal, paste, on_full, .. }, on_edit, on_submit, theme): a zeroed buffer, never a String; no paste, no input method; wiped when the window loses focus. Invalid, then disabled.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn password_section<'a>(value: &str, revealed: bool, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let toggle_label = if revealed {
        "Hide password"
    } else {
        "Show password"
    };

    components::section(
        "Password Field",
        column![
            primitives::password_field(
                "Enter password...",
                value,
                Message::PasswordFieldChanged,
                revealed,
                toggle_label,
                Message::PasswordRevealToggled,
                Some(Message::Noop),
                false,
                theme,
            ),
            primitives::caption(
                "Normal — click the eye (hover for its tooltip label) to toggle masking live; Enter submits.",
                theme,
            ),
            primitives::password_field(
                "Enter password...",
                "wrong-password",
                Message::PasswordFieldChanged,
                false,
                "Show password",
                Message::PasswordRevealToggled,
                None,
                true,
                theme,
            ),
            primitives::caption("invalid: true — same danger border/tint as text_field_validated, applied to the whole field frame.", theme),
            primitives::password_field_disabled("Enter password...", "disabled-value", false, theme),
            primitives::password_field_disabled("Enter password...", "disabled-value", true, theme),
            primitives::caption(
                "password_field_disabled(placeholder, value, revealed, theme) — masked and revealed disabled states.",
                theme,
            ),
            primitives::caption(
                "password_field(placeholder, value, on_change, revealed, toggle_label, on_toggle, on_submit, invalid, theme)",
                theme,
            ),
            primitives::password_field_read_only(
                "correct-horse-battery-staple",
                revealed,
                toggle_label,
                Message::PasswordRevealToggled,
                theme,
            ),
            primitives::caption(
                "Read-only — no on_input/on_submit, but the eye toggle still works live (shares this page's revealed state above): a saved Wi-Fi password shown next to its QR code.",
                theme,
            ),
            primitives::caption(
                "password_field_read_only(value, revealed, toggle_label, on_toggle, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
