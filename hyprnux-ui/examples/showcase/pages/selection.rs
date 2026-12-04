use iced::widget::{column, row};
use iced::Element;

use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// `chips`: the selected `chip`, then the filter chips shown (indices into
/// [`FILTERS`]).
pub fn view<'a>(
    (selected_chip, filter_chips): (usize, &[usize]),
    selected_segment: usize,
    checkbox_checked: bool,
    radio_selected: usize,
    radio_selected_h: usize,
    (menu_button_last, sort, open_sort): (Option<&'static str>, usize, bool),
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    column![
        chip_section(selected_chip, theme),
        filter_chip_section(filter_chips, theme),
        segmented_section(selected_segment, theme),
        checkbox_section(checkbox_checked, theme),
        radio_section(radio_selected, radio_selected_h, theme),
        menu_button_section(menu_button_last, theme),
        menu_trigger_section(sort, open_sort, theme),
        theme_toggle_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// The sort menu demo's orders; the first is the default.
pub const SORTS: [&str; 3] = ["A–Z", "Recently updated", "Relevance"];

/// A sort menu opened from a `menu_trigger`: the current order is checked,
/// and the pill takes the accent away from the default.
/// `open` is `--open-sort`.
fn menu_trigger_section<'a>(sort: usize, open: bool, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let trigger = primitives::menu_trigger(Some("Sort:"), SORTS[sort], None, sort != 0, theme);
    let items = SORTS
        .iter()
        .enumerate()
        .map(|(i, label)| {
            components::MenuItem::new(None, *label, Message::SortChosen(i)).checked(i == sort)
        })
        .collect();

    components::section(
        "Menu Trigger",
        column![
            if open {
                components::menu_button_opened(trigger, items, "showcase-sort-menu", theme)
            } else {
                components::menu_button(trigger, items, "showcase-sort-menu", theme)
            },
            primitives::caption(
                "menu_trigger(prefix, value, count, active, theme) (+ menu_trigger_with_icon) — \
                 the pill a menu_button or a popover_panel opens from; one Tab stop, Enter, \
                 Space or ArrowDown opens. MenuItem::checked marks the current order; away \
                 from the default the pill is tinted. The Feedback page's Filters trigger \
                 shows the icon and the count.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn menu_button_section<'a>(
    last: Option<&'static str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let trigger = primitives::button_with_icon(
        IconName::DotsThreeVertical,
        "Actions",
        primitives::ButtonVariant::Secondary,
        Message::Noop,
        theme,
    );

    let items = vec![
        components::MenuItem::new(
            Some(IconName::PencilSimple),
            "Rename",
            Message::MenuButtonSelected("Rename"),
        ),
        components::MenuItem::new(
            Some(IconName::Copy),
            "Duplicate",
            Message::MenuButtonSelected("Duplicate"),
        ),
        components::MenuItem::disabled(Some(IconName::Share), "Share (unavailable)"),
        components::MenuItem::new(
            Some(IconName::Trash),
            "Delete",
            Message::MenuButtonSelected("Delete"),
        )
        .destructive(),
    ];

    let last_label = last.unwrap_or("(none yet)");

    components::section(
        "Menu Button",
        column![
            components::menu_button(trigger, items, "showcase-menu-button", theme),
            primitives::caption(&format!("Last selected: {last_label}"), theme),
            primitives::caption(
                "menu_button(trigger, items, label, theme) — click/tap to open, \
                 outside click or Escape to dismiss, ArrowUp/ArrowDown to move the \
                 highlight, Enter to activate it. Built on Popover's Click trigger.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn checkbox_section<'a>(checked: bool, theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Checkbox",
        column![
            primitives::checkbox("Enable notifications", checked, Message::CheckboxToggled, theme),
            primitives::checkbox_disabled("Disabled, unchecked", false, theme),
            primitives::checkbox_disabled("Disabled, checked", true, theme),
            primitives::caption(
                "checkbox(label, checked, on_toggle, theme) | checkbox_disabled(label, checked, theme) | checkbox_row(checked, on_toggle, theme) — bare, for a list_row trailing control",
                theme,
            ),
            primitives::caption(
                "Keyboard: Tab reaches the live checkbox, Enter/Space toggles it. \
                 --page selection --focus-index 39 (default --nav sidebar) lands here — see \
                 cli.rs's --focus-index doc for how this page's indices are counted.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn radio_section<'a>(
    selected: usize,
    selected_h: usize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let options: &[&str] = &["Community", "Pro", "Enterprise"];
    components::section(
        "Radio Group",
        column![
            primitives::radio_group(options, selected, Message::RadioSelected, theme),
            primitives::radio_group_horizontal(
                options,
                selected_h,
                Message::RadioSelectedHorizontal,
                theme
            ),
            primitives::caption(
                "radio_group(options, selected, on_select, theme) | radio_group_horizontal(...)",
                theme,
            ),
            primitives::caption(
                "Keyboard: each group is one Tab stop; \u{2190}/\u{2192}/\u{2191}/\u{2193} move (and \
                 publish) the selection, wrapping at both ends; the ring surrounds the selected \
                 option, not the group. --page selection --focus-index 40 lands on \
                 the vertical group, 41 on the horizontal one.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn chip_section<'a>(selected: usize, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let labels = ["8 watt", "9 watt", "12 watt", "15 watt"];
    let chips: Vec<Element<'a, Message>> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| primitives::chip(label, i == selected, Message::ChipSelected(i), theme))
        .collect();

    components::section(
        "Chips",
        column![
            primitives::chip_group(chips, theme),
            primitives::caption(
                "chip(label, is_selected, on_press, theme) + chip_group(chips, theme)",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The removable-chip demo's filters; the add chip puts back a missing one.
pub const FILTERS: [&str; 3] = ["Free", "Verified publisher", "Works offline"];

fn filter_chip_section<'a>(shown: &[usize], theme: &HyprnuxTheme) -> Element<'a, Message> {
    let mut chips: Vec<Element<'a, Message>> = shown
        .iter()
        .map(|&filter| {
            primitives::removable_chip(FILTERS[filter], Message::FilterChipRemoved(filter), theme)
        })
        .collect();
    if shown.len() < FILTERS.len() {
        chips.push(primitives::add_chip(
            "Add a filter",
            Message::FilterChipAdded,
            theme,
        ));
    }

    components::section(
        "Removable chips",
        column![
            primitives::chip_group(chips, theme),
            primitives::caption(
                "removable_chip(label, on_remove, theme) + add_chip(label, on_press, theme). \
                 A click, Enter, Space, Backspace or Delete removes a chip; the focus moves to \
                 the next one.",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

fn segmented_section<'a>(selected: usize, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let items = vec![
        (
            Some(IconName::SunDim),
            "Auto",
            selected == 0,
            Message::SegmentSelected(0),
        ),
        (
            Some(IconName::SunDim),
            "Day",
            selected == 1,
            Message::SegmentSelected(1),
        ),
        (
            Some(IconName::Moon),
            "Night",
            selected == 2,
            Message::SegmentSelected(2),
        ),
    ];

    components::section(
        "Segmented Control",
        column![
            primitives::segmented_control(items, theme),
            primitives::caption(
                "segmented_control(items: Vec<(Option<IconName>, label, is_active, on_press)>, theme)",
                theme,
            ),
            primitives::segmented_control_disabled::<Message>(
                vec![
                    (Some(IconName::Sun), "Auto", false),
                    (None, "Day", true),
                    (None, "Night", false),
                ],
                theme,
            ),
            primitives::caption(
                "segmented_control_disabled(items: Vec<(Option<IconName>, label, is_active)>, theme) — same footprint, dimmed active/inactive segments, not a Tab stop.",
                theme,
            ),
            primitives::caption(
                "Keyboard: one Tab stop for the whole control, same \u{2190}/\u{2192}/\u{2191}/\u{2193} \
                 group behavior as Radio Group above. \
                 --page selection --focus-index 34 lands here.",
                theme,
            ),
            row![
                iced::widget::container(fitted_segments(selected, theme)).width(420.0),
                iced::widget::container(fitted_segments(selected, theme)).width(180.0),
            ]
            .spacing(theme.spacing().lg),
            primitives::caption(
                "components::first_fit(vec![segmented, dropdown]) — the first candidate that fits its width, the last otherwise: 420 px holds the segments, 180 px gets the dropdown",
                theme,
            ),
            primitives::segmented_control_sized(
                vec![
                    (None, "Inherit", selected == 0, Message::SegmentSelected(0)),
                    (None, "On", selected == 1, Message::SegmentSelected(1)),
                    (None, "Off", selected == 2, Message::SegmentSelected(2)),
                ],
                primitives::SegmentedSize::Compact,
                theme,
            ),
            primitives::caption(
                "segmented_control_sized(items, SegmentedSize::Compact, theme) — separate buttons sm apart, the active one Secondary; same Tab stop and arrows (_disabled_sized too)",
                theme,
            ),
            primitives::segmented_control(
                vec![
                    (None, "Small", false, Message::SegmentSelected(0)),
                    (None, "Medium", false, Message::SegmentSelected(1)),
                    (None, "Large", false, Message::SegmentSelected(2)),
                ],
                theme,
            ),
            primitives::caption(
                "No active option (a stored value matching none): nothing filled, the focus ring around the whole control, the first \u{2192} selects the first option and \u{2190} the last",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}

/// The segmented control above with owned labels, or its dropdown when it
/// doesn't fit (`components::first_fit`).
fn fitted_segments<'a>(selected: usize, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let labels = ["Automatic", "Always day", "Always night"];
    let segments = primitives::segmented_control(
        labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                (
                    None,
                    label.to_string(),
                    index == selected,
                    Message::SegmentSelected(index),
                )
            })
            .collect(),
        theme,
    );
    let options: Vec<String> = labels.iter().map(|label| label.to_string()).collect();
    let current = options[selected.min(2)].clone();
    let dropdown = primitives::pick_list(
        options.clone(),
        Some(&current),
        move |picked: String| {
            Message::SegmentSelected(options.iter().position(|o| *o == picked).unwrap_or(0))
        },
        theme,
    );
    components::first_fit(vec![segments, dropdown])
}

fn theme_toggle_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    // French localization example for `theme_toggle_with_labels` — see that
    // function's doc in `primitives::selection`.
    let fr_labels = primitives::ThemeToggleLabels::new("Clair", "Sombre", "Thème du système");

    components::section(
        "Theme Toggle",
        column![
            row![
                primitives::theme_toggle(theme.is_dark(), Message::ToggleTheme, theme),
                primitives::theme_toggle_with_labels(
                    theme.is_dark(),
                    Message::ToggleTheme,
                    &fr_labels,
                    theme,
                ),
            ]
            .spacing(theme.spacing().md),
            primitives::caption("theme_toggle(is_dark, on_toggle, theme)", theme,),
            primitives::caption(
                "Pressed, it gives this window its own theme over the desktop's, in memory \
                 only (HyprnuxTheme::toggle_window_theme), and turns into \"System theme\" \
                 to go back. --window-theme dark|light starts there.",
                theme,
            ),
            primitives::caption(
                "theme_toggle_with_labels(is_dark, on_toggle, &ThemeToggleLabels::new(\"Clair\", \"Sombre\", \"Thème du système\"), theme) — fr-FR example, right",
                theme,
            ),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
