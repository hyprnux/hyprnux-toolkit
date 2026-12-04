use iced::widget::{column, container};
use iced::{Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// State for the interactive Disclosure & Tooltip demos.
#[derive(Default)]
pub struct FeedbackState {
    pub disclosure_expanded: bool,
    pub disclosure_group_expanded: Option<usize>,
    /// `components::popover_panel` demo: the app's own open flag
    /// (`--open-panel`) and the panel's two switches.
    pub panel_open: bool,
    pub panel_free: bool,
    pub panel_hide_installed: bool,
    /// `components::results_panel` demo: the query, the result the arrows
    /// point to (an index into [`results_matching`]'s) and the last one
    /// opened (an index into [`RESULT_ITEMS`]).
    pub results_query: String,
    pub results_highlight: Option<usize>,
    pub results_opened: Option<usize>,
    /// `components::side_sheet` demo: `open` is the app's own flag.
    pub side_sheet_open: bool,
    /// `--side-sheet-material glass`.
    pub side_sheet_glass: bool,
    /// `--side-sheet-scrim`.
    pub side_sheet_scrim: bool,
    pub sheet_seconds: bool,
    pub sheet_twenty_four: bool,
    pub sheet_format: Option<String>,
    pub sheet_show_date: bool,
    pub sheet_audio: bool,
    pub sheet_printers: bool,
    pub sheet_font_size: Option<f64>,
    /// `--side-sheet-style`.
    pub side_sheet_style: components::SheetStyle,
}

pub fn view<'a>(state: &FeedbackState, variant: u8, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let page = column![
        popover_panel_section(state, theme),
        results_panel_section(state, theme),
        alerts_section(theme),
        alert_actions_section(theme),
        dialog_section(theme),
        modal_overlay_section(theme),
        dialog_actions_section(variant, theme),
        disclosure_tooltip_section(state, theme),
        side_sheet_section(theme),
    ]
    .spacing(theme.spacing().lg);

    page.into()
}

/// The demo sheet wrapped around `content`: `main.rs` passes the whole
/// page frame (header + scrollable), the area right of the sidebar, never
/// the page's inner column: the sheet must sit outside the page's
/// scrollable to get a bounded height. The sheet is always in the tree
/// (open or closed), so the page keeps its scroll state.
pub fn with_side_sheet<'a>(
    content: Element<'a, Message>,
    state: &FeedbackState,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    components::side_sheet(
        content,
        state.side_sheet_open,
        side_sheet_content(state, theme),
        Message::CloseSideSheet,
        components::SideSheetOptions {
            scrim: state.side_sheet_scrim,
            style: state.side_sheet_style,
            material: if state.side_sheet_glass {
                components::SheetMaterial::Glass
            } else {
                components::SheetMaterial::Opaque
            },
            ..Default::default()
        },
        theme,
    )
}

/// The caller-built sheet content: the shared `side_sheet_header`, a
/// scrolling settings-like body (two grouped lists) and a sticky footer.
/// The component adds no padding, so the caller pads each part.
fn side_sheet_content<'a>(state: &FeedbackState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let sp = theme.spacing();
    let header =
        components::side_sheet_header("Clock", Some("Bar › Clock"), Message::CloseSideSheet, theme);

    let display = components::grouped_list(
        vec![
            components::list_row(
                None,
                "Show seconds",
                Some("Tick every second instead of every minute"),
                primitives::switch(state.sheet_seconds, Some(Message::SideSheetSeconds), theme),
                theme,
            ),
            components::list_row(
                None,
                "24-hour clock",
                None,
                primitives::switch(
                    state.sheet_twenty_four,
                    Some(Message::SideSheetTwentyFour),
                    theme,
                ),
                theme,
            ),
            components::list_row(
                None,
                "Show date",
                Some("Next to the time in the bar"),
                primitives::switch(state.sheet_show_date, Some(Message::SideSheetDate), theme),
                theme,
            ),
        ],
        theme,
    );

    let formats = ["Short", "Long", "ISO 8601"].map(String::from);
    let selected = state.sheet_format.clone().unwrap_or_else(|| "Short".into());
    let font_size = state.sheet_font_size.unwrap_or(14.0);
    let format = components::grouped_list(
        vec![
            components::list_row(
                None,
                "Date format",
                None,
                primitives::pick_list(
                    formats.to_vec(),
                    Some(&selected),
                    Message::SideSheetFormat,
                    theme,
                ),
                theme,
            ),
            components::list_row(
                None,
                "Font size",
                Some(&format!("{font_size:.0} pt")),
                container(primitives::slider(
                    10.0,
                    24.0,
                    font_size,
                    1.0,
                    Message::SideSheetFontSize,
                    theme,
                ))
                .width(160),
                theme,
            ),
        ],
        theme,
    );

    // A settings form as Settings draws one (bare toggles, no card) with
    // its info note on top: the note's banner and the off-tracks.
    let sign_in = column![
        components::alert(
            IconName::Info,
            "Takes effect at the next sign-in.",
            components::AlertVariant::Info,
            None,
            theme,
        ),
        primitives::toggle(
            "Audio devices",
            Some("Direct access to sound cards"),
            state.sheet_audio,
            Message::SideSheetAudio,
            theme,
        ),
        primitives::toggle(
            "Printers",
            None,
            state.sheet_printers,
            Message::SideSheetPrinters,
            theme,
        ),
    ]
    .spacing(sp.sm);

    let groups = column![
        sign_in,
        column![components::group_header("Display", theme), display].spacing(sp.xs),
        column![components::group_header("Format", theme), format].spacing(sp.xs),
    ]
    .spacing(sp.lg);
    let body = components::themed_scrollable(container(groups).padding([0.0, sp.lg]), theme);

    let footer = container(components::dialog_actions(
        "Cancel",
        Message::CloseSideSheet,
        "Save",
        Some(Message::CloseSideSheet),
        components::DialogActionKind::Primary,
        theme,
    ))
    .padding(sp.lg);

    column![
        header,
        container(body).height(Length::Fill),
        primitives::divider(theme),
        footer,
    ]
    .into()
}

/// `components::side_sheet(base, open, sheet, on_close, options, theme)` —
/// the button that opens the demo. `--open-side-sheet` starts it open.
fn side_sheet_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Side sheet",
        column![
            primitives::button(
                "Open side sheet",
                primitives::ButtonVariant::Primary,
                Message::ShowSideSheet,
                theme,
            ),
            primitives::caption(
                "side_sheet(base, open, sheet, on_close, SideSheetOptions { .. }, theme) — a \
                 modal panel sliding in from the right over the page; Escape or a click on the \
                 backdrop publishes on_close. The caller builds header, body and footer. \
                 QA flags: --open-side-sheet, --side-sheet-material opaque|glass, \
                 --side-sheet-scrim.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// A "Filters" trigger opening a panel of two switches and the footer.
fn popover_panel_section<'a>(state: &FeedbackState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let on = u32::from(state.panel_free) + u32::from(state.panel_hide_installed);
    let any_on = on > 0;
    let trigger = primitives::menu_trigger_with_icon(
        IconName::Funnel,
        None,
        "Filters",
        any_on.then_some(on),
        any_on,
        theme,
    );
    let content = column![
        primitives::toggle(
            "Free software only",
            Some("Leaves out apps with no known license"),
            state.panel_free,
            Message::PanelFree,
            theme,
        ),
        primitives::toggle(
            "Hide installed apps",
            None,
            state.panel_hide_installed,
            Message::PanelHideInstalled,
            theme,
        ),
        components::panel_footer(
            "Reset",
            any_on.then_some(Message::PanelReset),
            "Done",
            Message::PanelOpen(false),
            theme,
        ),
    ]
    .spacing(theme.spacing().sm);

    components::section(
        "Popover panel",
        column![
            container(components::popover_panel(
                trigger,
                content,
                state.panel_open,
                Message::PanelOpen,
                components::PanelOptions {
                    align: components::PopoverAlign::Start,
                    width: 360.0,
                },
                theme,
            )),
            primitives::caption(
                "popover_panel(trigger, content, is_open, on_open_change, PanelOptions { align, \
                 width }, theme) + panel_footer(reset, on_reset, done, on_done, theme) — menu \
                 glass over the page; Tab stays inside, Escape closes from any control, an \
                 outside click closes without reaching what is under it, and the focus is back \
                 on the trigger. QA flag: --open-panel.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The `results_panel` demo's results: a title and where it lives.
pub const RESULT_ITEMS: [(&str, &str); 6] = [
    ("Wallpaper", "Personalization › Appearance › Wallpaper"),
    ("Wi-Fi", "System › Network › Wi-Fi"),
    ("Window rounding", "Personalization › Windows › Rounding"),
    ("Keyboard layout", "System › Keyboard › Layout"),
    ("Lock screen", "System › Lock screen"),
    ("Night light", "System › Display › Night light"),
];

/// The [`RESULT_ITEMS`] whose title holds `query`, ignoring case, as
/// indices into it.
pub fn results_matching(query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    RESULT_ITEMS
        .iter()
        .enumerate()
        .filter(|(_, (title, _))| title.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect()
}

/// A search field whose results float under it while it holds a query,
/// walked with Up/Down and opened with Enter from the field.
fn results_panel_section<'a>(state: &FeedbackState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let open = !state.results_query.is_empty();
    let field = primitives::search_field_with_keys(
        "Search settings",
        &state.results_query,
        Message::ResultsQuery,
        Message::ResultsDismiss,
        "showcase-results-field",
        move |key| open.then_some(Message::ResultsKey(key)),
        theme,
    );
    let matching = results_matching(&state.results_query);
    let results: Element<'a, Message> = if matching.is_empty() {
        primitives::caption("No results", theme)
    } else {
        column(matching.iter().enumerate().map(|(position, &item)| {
            let (title, path) = RESULT_ITEMS[item];
            components::search_result_row(
                components::ItemIcon::Glyph(IconName::Gear),
                title,
                path,
                components::SearchResultOptions {
                    highlighted: state.results_highlight == Some(position),
                    ..Default::default()
                },
                Message::ResultsOpened(item),
                theme,
            )
        }))
        .spacing(theme.spacing().xxs)
        .into()
    };
    let opened = match state.results_opened {
        Some(item) => format!("Opened: {}", RESULT_ITEMS[item].0),
        None => "Nothing opened yet".to_string(),
    };

    components::section(
        "Results panel",
        column![
            container(components::results_panel(
                field,
                results,
                open,
                Message::ResultsDismiss,
                components::PanelOptions {
                    align: components::PopoverAlign::Start,
                    width: 420.0,
                },
                theme,
            ))
            .width(420.0),
            primitives::caption(&opened, theme),
            primitives::caption(
                "results_panel(field, content, is_open, on_dismiss, PanelOptions, theme) — the \
                 panel's sibling for a search's live results: the field keeps the focus and the \
                 typing; Up/Down move the highlight (next_result, wrapping), Enter opens it, \
                 Escape or a click outside dismisses; the rows are no Tab stops.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn alerts_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Alerts",
        column![
            components::alert(
                IconName::CheckCircle,
                "Droplets installed successfully.",
                components::AlertVariant::Success,
                Some(Message::DismissAlert),
                theme,
            ),
            components::alert(
                IconName::WarningCircle,
                "Some packages may conflict with existing configuration.",
                components::AlertVariant::Warning,
                Some(Message::DismissAlert),
                theme,
            ),
            components::alert(
                IconName::XCircle,
                "Failed to sync repositories. Check network connection.",
                components::AlertVariant::Danger,
                Some(Message::DismissAlert),
                theme,
            ),
            components::alert(
                IconName::Info,
                "A new version of Hyprnux is available.",
                components::AlertVariant::Info,
                None,
                theme,
            ),
            primitives::caption("alert(icon, message, variant, on_dismiss?, theme)", theme,),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn alert_actions_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Alert with Action",
        column![
            components::alert_action(
                IconName::ArrowsClockwise,
                "Repository sync failed. Retry?",
                components::AlertVariant::Warning,
                "Retry",
                Message::Noop,
                theme,
            ),
            components::alert_action(
                IconName::Download,
                "3 updates available for your system.",
                components::AlertVariant::Info,
                "Update Now",
                Message::Noop,
                theme,
            ),
            primitives::caption(
                "alert_action(icon, message, variant, action_label, on_action, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn disclosure_tooltip_section<'a>(
    state: &FeedbackState,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let group_items = vec![
        (
            "What is a droplet?",
            primitives::body(
                "A YAML bundle of config patches, packages and scripts, applied when its hardware selector matches.",
                theme,
            ),
        ),
        (
            "How does edition gating work?",
            primitives::body(
                "Pro/Enterprise editions hold new packages back 7/30 days before promoting them from the -testing channel.",
                theme,
            ),
        ),
    ];

    components::section(
        "Disclosure & Tooltip",
        column![
            components::disclosure(
                "Advanced options",
                state.disclosure_expanded,
                Message::DisclosureToggled,
                primitives::body(
                    "Indented 24px below the header, shown only while expanded.",
                    theme,
                ),
                theme,
            ),
            components::disclosure_group(
                group_items,
                state.disclosure_group_expanded,
                Message::DisclosureGroupToggle,
                theme,
            ),
            components::tooltip(
                primitives::button(
                    "Hover me",
                    primitives::ButtonVariant::Secondary,
                    Message::Noop,
                    theme,
                ),
                "A Thick-tier raised card — never glass-on-glass.",
                components::TooltipPosition::Top,
                theme,
            ),
            primitives::caption(
                "disclosure(title, expanded, on_toggle, body, theme) | disclosure_group(items, expanded, on_toggle, theme) | tooltip(content, tip, position, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn dialog_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Dialog / Confirmation Dialog",
        column![
            primitives::button(
                "Open Confirmation Dialog",
                primitives::ButtonVariant::Primary,
                Message::ShowDialog,
                theme,
            ),
            primitives::caption(
                "dialog(content, width, theme) | confirmation_dialog(icon, title, message, confirm, cancel, ...) \
                 — Enter confirms, Escape cancels (dialog_confirm_pressed/escape_pressed)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// `components::modal_overlay(base, dialog, on_dismiss, theme)` — draws
/// this whole (deliberately "busy": alerts, the dialog button above,
/// disclosure/tooltip sections below) page as `base`, as it is (no veil),
/// with a `confirmation_dialog_panel` centered on top. `--open-modal` starts
/// it already open for a deterministic bench shot.
fn modal_overlay_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Modal Overlay",
        column![
            iced::widget::row![
                primitives::button(
                    "Open Modal Overlay",
                    primitives::ButtonVariant::Primary,
                    Message::ShowModalDemo,
                    theme,
                ),
                primitives::button(
                    "Rename…",
                    primitives::ButtonVariant::Secondary,
                    Message::ShowFieldModal,
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            primitives::caption(
                "modal_overlay(base, dialog, on_dismiss, theme) — no veil: the busy content \
                 behind stays as it is; click outside the dialog or press \
                 Escape to dismiss. Pair `dialog_panel`/`confirmation_dialog_panel` with it \
                 (not `dialog`/`confirmation_dialog`, which are already full-screen-wrapped). \
                 modal_overlay_maybe(base, Option<dialog>, ..) keeps base in the same tree \
                 open or closed, so the page keeps its scroll and focus (used here). \
                 Tab and Shift+Tab loop inside the open dialog; the page below gets no key. \
                 Opened with Enter, the dialog's first button has the focus; on close the button \
                 that opened it has it back. A dialog with a text field (Rename…) opens with its \
                 first field focused, after a click too: type at once.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The Rename… demo's panel: a dialog whose one text field takes the focus
/// when it opens (`modal_overlay_maybe`'s rule), Enter renames.
pub fn field_modal_panel<'a>(name: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let valid = !name.trim().is_empty();
    let content = column![
        primitives::heading("Rename Folder", primitives::HeadingLevel::Small, theme),
        primitives::body("Type a new name: the field already has the focus.", theme),
        primitives::text_field_validated(
            "Name",
            name,
            Message::FieldModalEdited,
            valid.then_some(Message::CloseFieldModal),
            !valid,
            theme,
        ),
        components::dialog_actions(
            "Cancel",
            Message::CloseFieldModal,
            "Rename",
            valid.then_some(Message::CloseFieldModal),
            components::DialogActionKind::Primary,
            theme,
        ),
    ]
    .spacing(theme.spacing().md);
    components::dialog_panel(content, 360.0, theme)
}

/// `--variant`: `1` (default) = `DialogActionsStyle::RightAligned`
/// (macOS-style, buttons hug the trailing edge); `2` =
/// `DialogActionsStyle::FullWidth` (GNOME/mobile-style, both buttons share
/// the row's full width). Shown at a dialog-like fixed width so both read
/// as an actual footer, not just an isolated button row.
fn dialog_actions_section<'a>(variant: u8, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let style = if variant == 2 {
        components::DialogActionsStyle::FullWidth
    } else {
        components::DialogActionsStyle::RightAligned
    };

    let footer = |kind, on_primary| {
        iced::widget::container(components::dialog_actions_styled(
            "Cancel",
            Message::Noop,
            if matches!(kind, components::DialogActionKind::Destructive) {
                "Forget Network"
            } else {
                "Save"
            },
            on_primary,
            kind,
            style,
            theme,
        ))
        .width(iced::Length::Fixed(360.0))
    };

    components::section(
        "Dialog Actions (footer)",
        column![
            footer(components::DialogActionKind::Primary, Some(Message::Noop)),
            footer(
                components::DialogActionKind::Destructive,
                Some(Message::Noop)
            ),
            footer(components::DialogActionKind::Primary, None),
            primitives::caption(
                "dialog_actions(secondary_label, on_secondary, primary_label, on_primary, kind, theme) \
                 — Primary / Destructive kind, on_primary: None disabling the primary button; \
                 dialog_actions_styled(.., DialogActionsStyle, theme) picks the row shape \
                 (--variant 1 = RightAligned, 2 = FullWidth)",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
