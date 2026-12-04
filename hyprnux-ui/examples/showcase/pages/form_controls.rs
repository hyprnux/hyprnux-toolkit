use std::sync::Arc;

use iced::widget::{column, container, row, Space, Stack};
use iced::{Color, Element, Length, Theme};

use hyprnux_ui::components;
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::primitives::{NumberFormat, NumberInputStyle, TimeFieldStyle, TimeLabels};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// A real-world device name long enough to overflow a narrow `pick_list`
/// trigger (a network adapter name, as in `hyprnux-settings`' Wi-Fi
/// picker): the label must fade out before the chevron, not run under it.
const LONG_TRIGGER_LABEL: &str =
    "Realtek Semiconductor Corp. RTL8822CE 802.11ac PCIe Wireless Network Adapter";

/// Shared data for the form controls demo page.
pub struct FormControlsState {
    pub toggle_value: bool,
    pub slider_value: f64,
    /// Last value `Message::SliderReleased` copied `slider_value` into —
    /// `None` until the slider below has been dragged and released at
    /// least once (the `slider_with_release` demo).
    pub slider_released_value: Option<f64>,
    pub dropdown_selected: String,
    pub dropdown_options: Vec<String>,
    /// The "Pick List / Dropdown" section's long-label overflow
    /// demo. A single-option list: this demo exists to show the fade, not
    /// to be picked from.
    pub long_label_options: Vec<String>,
    pub long_label_selected: String,
    pub number_value: f64,
    pub color_value: String,
    pub color_presets: Vec<String>,
    pub list_items: Vec<String>,
    /// The rows of the `editable_list_with_status` example.
    pub status_list_items: Vec<String>,
    /// Select section — see `view`'s "Select" section for what
    /// each of these four demos exists to show.
    pub select_short_options: Vec<String>,
    pub select_short_selected: String,
    pub select_long_options: Vec<String>,
    pub select_long_selected: String,
    pub select_placeholder_options: Vec<String>,
    pub select_placeholder_selected: Option<String>,
    pub select_busy_options: Vec<String>,
    pub select_busy_selected: String,
    /// The "States" section's disabled `option_picker` demo. Never
    /// actually read (a disabled `option_picker` returns before ever
    /// touching `state` — see that function's own doc), but still owned
    /// here rather than a function-local temporary: `option_picker` takes
    /// `state: &'a OptionPickerState`, and `'a` is this page's own
    /// `FormControlsState` lifetime, not `view`'s call frame.
    pub option_picker_disabled_state: components::OptionPickerState,
    /// "Time Field" section — the first (24h) demo, seeded at
    /// 19:00 ("dark from 19:00 to 07:00", `hyprnux-settings`' own first
    /// consumer example). `--time-field-select` targets *this* instance
    /// (index 0 among `time_field` instances on the page — see
    /// `time_field_select`'s own doc), so it must stay the first one
    /// rendered in `view`'s "Time Field" section.
    pub time_field_24h: Option<(u8, u8)>,
    /// The 12h demo, seeded at the same 19:00 (shows "07:00 PM") so the
    /// 24h/12h conversion is visible side by side.
    pub time_field_12h: Option<(u8, u8)>,
    /// The placeholder ("--:--") demo — starts at `None`.
    pub time_field_none: Option<(u8, u8)>,
    /// The "Slider and Field" demos, one per [`SLIDER_FIELD_DEMOS`] row.
    pub slider_fields: Vec<SliderFieldDemo>,
}

/// One "Slider and Field" row: its committed value and what is being typed.
pub struct SliderFieldDemo {
    pub value: f64,
    pub state: components::SliderFieldState,
}

/// The format every "Slider and Field" demo shows its values in.
static PLAIN: NumberFormat = NumberFormat {
    decimal_separator: '.',
    group_separator: None,
};

/// The "Slider and Field" rows: a label and their starting value.
const SLIDER_FIELD_DEMOS: [(&str, f64); 5] = [
    ("In the slider's range", 0.4),
    ("Past the slider (hard max 3)", 2.2),
    ("Refused by the hard max", 0.8),
    ("Open above, in %", 140.0),
    ("Disabled", 0.6),
];

/// The config of "Slider and Field" row `index` at `value`.
pub fn slider_field_config(index: usize, value: f64) -> components::SliderFieldConfig<'static> {
    let percent = index == 3;
    components::SliderFieldConfig {
        value,
        slider_range: if percent { 0.0..=100.0 } else { 0.0..=1.0 },
        hard_min: Some(0.0),
        hard_max: if percent { None } else { Some(3.0) },
        step: if percent { 1.0 } else { 0.05 },
        suffix: percent.then(|| "%".to_string()),
        format: &PLAIN,
        field_width: None,
        disabled: index == 4,
    }
}

fn slider_field_demos() -> Vec<SliderFieldDemo> {
    SLIDER_FIELD_DEMOS
        .iter()
        .enumerate()
        .map(|(index, &(_, value))| {
            let mut state = components::SliderFieldState::default();
            if index == 2 {
                // Typed past the hard max, then Enter: shown in error.
                let config = slider_field_config(index, value);
                for event in [
                    components::SliderFieldEvent::Typed("3.5".into()),
                    components::SliderFieldEvent::Submitted,
                ] {
                    components::slider_field_update(&mut state, &config, event);
                }
            }
            SliderFieldDemo { value, state }
        })
        .collect()
}

impl Default for FormControlsState {
    fn default() -> Self {
        Self {
            toggle_value: true,
            slider_value: 50.0,
            slider_released_value: None,
            dropdown_selected: "Inter".to_string(),
            dropdown_options: vec![
                "Inter".to_string(),
                "SF Pro".to_string(),
                "Roboto".to_string(),
                "Noto Sans".to_string(),
            ],
            long_label_options: vec![LONG_TRIGGER_LABEL.to_string()],
            long_label_selected: LONG_TRIGGER_LABEL.to_string(),
            number_value: 40.0,
            color_value: "#4D8FEB".to_string(),
            color_presets: vec![
                "#4D8FEB".to_string(),
                "#4DC77A".to_string(),
                "#EBB833".to_string(),
                "#EB5252".to_string(),
                "#9B59B6".to_string(),
            ],
            list_items: vec![
                "firefox".to_string(),
                "foot".to_string(),
                "nautilus".to_string(),
            ],
            status_list_items: vec!["firefox".to_string(), "kitty".to_string(), ".*".to_string()],
            select_short_options: vec![
                "Alpha".to_string(),
                "Beta".to_string(),
                "Gamma".to_string(),
            ],
            select_short_selected: "Alpha".to_string(),
            select_long_options: (1..=24).map(|i| format!("Option {i}")).collect(),
            select_long_selected: "Option 1".to_string(),
            select_placeholder_options: vec![
                "Small".to_string(),
                "Medium".to_string(),
                "Large".to_string(),
            ],
            select_placeholder_selected: None,
            select_busy_options: vec!["Red".to_string(), "Green".to_string(), "Blue".to_string()],
            select_busy_selected: "Red".to_string(),
            option_picker_disabled_state: components::OptionPickerState::default(),
            time_field_24h: Some((19, 0)),
            time_field_12h: Some((19, 0)),
            time_field_none: None,
            slider_fields: slider_field_demos(),
        }
    }
}

/// A row of saturated color blocks behind `content` — deliberately "busy"
/// content for judging a `pick_list` trigger/dropdown's legibility over
/// arbitrary page content (the problem the pick_list rebuild fixes: an
/// open list drawn fully transparent, with no backdrop effect, was hard
/// to read over busy content). Not a design pattern any real page should
/// copy — this exists only to stress-test contrast in this one demo.
/// What the `editable_list_with_status` example says about a row, by its text.
fn list_item_status(item: &str) -> components::ListItemStatus {
    match item {
        "kitty" => components::ListItemStatus::Warning(
            "Matches every kitty window — be more specific".to_string(),
        ),
        ".*" => components::ListItemStatus::Error("Matches every window: refused".to_string()),
        _ => components::ListItemStatus::Normal,
    }
}

fn busy_backdrop<'a>(content: Element<'a, Message>, theme: &HyprnuxTheme) -> Element<'a, Message> {
    const HEIGHT: f32 = 120.0;
    let swatches = [
        Color::from_rgb8(214, 40, 40),
        Color::from_rgb8(244, 180, 0),
        Color::from_rgb8(60, 168, 90),
        Color::from_rgb8(40, 110, 220),
        Color::from_rgb8(160, 60, 200),
        Color::from_rgb8(20, 180, 190),
    ];

    let mut stripes = row![].width(Length::Fill).height(Length::Fixed(HEIGHT));
    for color in swatches {
        stripes = stripes.push(
            container(Space::new().width(Length::Fill).height(Length::Fill))
                .width(Length::FillPortion(1))
                .height(Length::Fill)
                .style(move |_theme: &Theme| container::Style {
                    background: Some(color.into()),
                    ..Default::default()
                }),
        );
    }

    let overlay = container(content)
        .width(Length::Fill)
        .height(Length::Fixed(HEIGHT))
        .padding(theme.spacing().lg)
        .align_y(iced::Alignment::Center);

    Stack::new()
        .push(stripes)
        .push(overlay)
        .width(Length::Fill)
        .height(Length::Fixed(HEIGHT))
        .into()
}

/// `open_select` is `--open-select` (see `cli::CliArgs`'s own doc) — forces
/// the "Over busy content" demo's dropdown already open
/// (`primitives::pick_list_opened`), so its legibility can be
/// screenshotted deterministically, with no live click needed — same
/// convention as `--open-menu`/`GlassItems`'s `open_menu`.
///
/// `number_style` is `--number-style 1|2|3` — see `NumberInputStyle`'s own
/// doc for what each one looks like; it only affects the "Number Input"
/// section's live, editable demo (the min/max-clamped ones below it always
/// show all three styles side by side, disabled-end states included, since
/// those exist to compare the styles rather than to be driven live).
/// Light presets for the dimmed color picker demo.
static LIGHT_PRESETS: std::sync::LazyLock<Vec<String>> =
    std::sync::LazyLock::new(|| ["#F5F5F7", "#D9DCE3", "#4D8FEB"].map(String::from).to_vec());

pub fn view<'a>(
    state: &'a FormControlsState,
    open_select: bool,
    number_style: NumberInputStyle,
    time_field_style: TimeFieldStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let ampm_labels = TimeLabels {
        am: "AM".to_string(),
        pm: "PM".to_string(),
    };
    let selected_opt = state
        .dropdown_options
        .iter()
        .find(|o| o.as_str() == state.dropdown_selected);

    column![
        // Toggle
        components::section(
            "Toggle",
            column![
                primitives::toggle(
                    "Enable feature",
                    Some("Toggles a boolean setting on or off"),
                    state.toggle_value,
                    Message::ToggleChanged,
                    theme,
                ),
                primitives::caption(
                    "toggle(label, description, is_enabled, on_toggle, theme)",
                    theme,
                ),
                iced::widget::row![
                    primitives::switch(state.toggle_value, Some(Message::ToggleChanged), theme),
                    primitives::switch(true, None::<fn(bool) -> Message>, theme),
                    primitives::switch(false, None::<fn(bool) -> Message>, theme),
                ]
                .spacing(theme.spacing().md)
                .align_y(iced::Alignment::Center),
                primitives::caption(
                    "switch(is_on, on_toggle: Option<Fn(bool) -> Message>, theme) — bare, shrink-sized; live, disabled on, disabled off",
                    theme,
                ),
                // A VPN-like `grouped_list`/`list_row` row with a trailing
                // `switch`, on and off — the settings-row shape where a
                // light-theme off-track is hardest to see. Kept here, next
                // to the bare `switch` demo above, so the track is checked
                // in the row context it actually ships in, not just in
                // isolation.
                components::grouped_list(
                    vec![
                        components::list_row(
                            Some(IconName::Shield),
                            "VPN",
                            Some("Connected — Company network"),
                            primitives::switch(true, Some(|_| Message::Noop), theme),
                            theme,
                        ),
                        components::list_row(
                            Some(IconName::Shield),
                            "VPN",
                            Some("Not connected"),
                            primitives::switch(false, Some(|_| Message::Noop), theme),
                            theme,
                        ),
                    ],
                    theme,
                ),
                primitives::caption(
                    "grouped_list(rows, theme) of list_row(.., switch(..), theme) — VPN on/off; \
                     check the off row's track against both this list surface and the page behind it",
                    theme,
                ),
                primitives::caption(
                    "Keyboard: Tab/Shift+Tab reaches every enabled toggle/switch above, Enter/Space \
                     flips it — same focus-ring rule as the Buttons page.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // States
        components::section(
            "States",
            column![
                primitives::toggle_disabled::<Message>(
                    "Disabled (on)",
                    Some("toggle_disabled — Status::Disabled, dimmed accent + foreground"),
                    true,
                    theme,
                ),
                primitives::toggle_disabled::<Message>(
                    "Disabled (off)",
                    None,
                    false,
                    theme,
                ),
                primitives::body("radio_group_disabled", theme),
                primitives::radio_group_disabled::<Message>(
                    &["Community", "Pro", "Enterprise"],
                    1,
                    theme,
                ),
                primitives::caption(
                    "radio_group_disabled(options, selected, theme) — iced 0.14's radio::Status has no Disabled variant and Radio::new bakes on_click in unconditionally, so this is a non-interactive stand-in glyph, not the real Radio widget with on_click_maybe(None) — see primitives::selection's radio_glyph_disabled doc.",
                    theme,
                ),
                primitives::body("pick_list_disabled / pick_list_disabled_with_placeholder", theme),
                row![
                    primitives::pick_list_disabled::<String, Message>(
                        state.dropdown_options.as_slice(),
                        selected_opt,
                        theme,
                    ),
                    primitives::pick_list_disabled_with_placeholder::<String, Message>(
                        state.select_placeholder_options.as_slice(),
                        None,
                        "Choose a size…",
                        theme,
                    ),
                ]
                .spacing(theme.spacing().md),
                primitives::caption(
                    "pick_list_disabled(options, selected, theme) | pick_list_disabled_with_placeholder(options, selected, placeholder, theme) — dimmed trigger only, no Popover/menu ever built, so it can't open.",
                    theme,
                ),
                primitives::body("components::option_picker, disabled", theme),
                components::option_picker(
                    &state.option_picker_disabled_state,
                    components::OptionPickerConfig::<String>::new(
                        &[],
                        None,
                        "Select…",
                        "Search…",
                        "No match",
                        "form-controls-option-picker-disabled",
                    )
                    .disabled(true),
                    |_event: components::OptionPickerEvent| Message::Noop,
                    theme,
                ),
                primitives::caption(
                    "option_picker(state, config.disabled(true), on_event, theme) — same dimmed-trigger-only shortcut as pick_list_disabled; state/on_event are never touched while disabled.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Slider
        components::section(
            "Slider",
            column![
                iced::widget::row![
                    primitives::slider_with_release(
                        0.0,
                        100.0,
                        state.slider_value,
                        1.0,
                        Message::SliderChanged,
                        Some(Message::SliderReleased),
                        theme,
                    ),
                    primitives::body(&format!("{:.0}", state.slider_value), theme),
                ]
                .spacing(theme.spacing().md)
                .align_y(iced::Alignment::Center),
                primitives::caption(
                    "slider_with_release(min, max, value, step, on_change, on_release, theme) — slider(..) keeps its old signature, rendering the same with on_release: None",
                    theme,
                ),
                primitives::slider_disabled::<Message>(0.0, 100.0, 50.0, theme),
                primitives::caption(
                    "slider_disabled(min, max, value, theme) — inert, dimmed, not a Tab stop (iced's Slider has no Disabled status, so it is a small paint-only widget with the same geometry).",
                    theme,
                ),
                primitives::caption(
                    &match state.slider_released_value {
                        Some(v) => format!("Released at: {v:.0}"),
                        None => "Released at: (drag and release the slider above)".to_string(),
                    },
                    theme,
                ),
                primitives::caption(
                    "Keyboard: Tab reaches the slider, \u{2190}/\u{2192}/\u{2191}/\u{2193} step by 1, \
                     Home/End jump to min/max. --page form-controls --focus-index 32 \
                     (default --nav sidebar) lands here — see cli.rs's --focus-index doc.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Pick List / Dropdown
        components::section(
            "Pick List / Dropdown",
            column![
                primitives::pick_list(
                    state.dropdown_options.as_slice(),
                    selected_opt,
                    Message::DropdownSelected,
                    theme,
                ),
                primitives::caption("pick_list(options, selected, on_select, theme)", theme,),
                primitives::caption(
                    "Keyboard: Tab reaches the trigger, Enter/Space/\u{2193} opens the menu, arrows \
                     move the highlight, Enter picks, Escape closes and returns focus to the \
                     trigger. --page form-controls --focus-index 33 lands here.",
                    theme,
                ),
                // A trigger label long enough to reach the chevron;
                // width-constrained so it overflows
                // at the showcase's default window size, live next to its
                // disabled counterpart with the exact same label.
                row![
                    container(primitives::pick_list(
                        state.long_label_options.as_slice(),
                        Some(&state.long_label_selected),
                        Message::LongLabelSelected,
                        theme,
                    ))
                    .width(Length::Fixed(280.0)),
                    container(primitives::pick_list_disabled::<String, Message>(
                        state.long_label_options.as_slice(),
                        Some(&state.long_label_selected),
                        theme,
                    ))
                    .width(Length::Fixed(280.0)),
                ]
                .spacing(theme.spacing().md),
                primitives::caption("A long label fades out before the chevron", theme),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Select — built on Popover, see
        // `primitives::pick_list_with_placeholder`'s doc.
        components::section(
            "Select",
            column![
                primitives::body("Short list", theme),
                primitives::pick_list(
                    state.select_short_options.as_slice(),
                    Some(&state.select_short_selected),
                    Message::SelectShortChosen,
                    theme,
                ),
                primitives::body("Long list (scrolls)", theme),
                primitives::pick_list(
                    state.select_long_options.as_slice(),
                    Some(&state.select_long_selected),
                    Message::SelectLongChosen,
                    theme,
                ),
                primitives::body("Placeholder", theme),
                primitives::pick_list_with_placeholder(
                    state.select_placeholder_options.as_slice(),
                    state.select_placeholder_selected.as_ref(),
                    "Choose a size…",
                    Message::SelectPlaceholderChosen,
                    theme,
                ),
                primitives::body("Over busy content", theme),
                busy_backdrop(
                    if open_select {
                        primitives::pick_list_opened(
                            state.select_busy_options.as_slice(),
                            Some(&state.select_busy_selected),
                            Message::SelectBusyChosen,
                            theme,
                        )
                    } else {
                        primitives::pick_list(
                            state.select_busy_options.as_slice(),
                            Some(&state.select_busy_selected),
                            Message::SelectBusyChosen,
                            theme,
                        )
                    },
                    theme,
                ),
                primitives::caption(
                    "pick_list(options, selected, on_select, theme) | pick_list_with_placeholder(options, selected, placeholder, on_select, theme) — rebuilt on Popover with a real menu material (--menu-material 1|2); --open-select forces the busy-content demo open for QA.",
                    theme,
                ),
                primitives::caption(
                    "Keyboard: same trigger behavior as Pick List / Dropdown above. \
                     --page form-controls --focus-index 34|35|36|37 lands on Short/Long/\
                     Placeholder/Busy in that order.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Number Input — `--number-style 1|2|3` (`NumberInputStyle::Inline`
        // default, `MacOs`, `Ios`; see that enum's doc for the "zone within
        // a zone" bug this replaced: two bordered Secondary buttons
        // nested inside an outer bordered surface).
        components::section(
            "Number Input",
            column![
                primitives::number_input_styled(
                    state.number_value,
                    0.0,
                    100.0,
                    4.0,
                    Some("px".to_string()),
                    &primitives::NumberFormat::default(),
                    Message::NumberChanged,
                    number_style,
                    theme,
                ),
                primitives::caption(
                    "number_input_styled(value, min, max, step, suffix, format, on_change, style, theme) — style from --number-style 1|2|3 (Inline default, MacOs, Ios). number_input/number_input_with_format keep their old signatures and render NumberInputStyle::default() (Inline).",
                    theme,
                ),
                iced::widget::row![
                    primitives::number_input_disabled::<Message>(
                        state.number_value,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        theme,
                    ),
                    primitives::number_input_disabled_styled::<Message>(
                        state.number_value,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        number_style,
                        theme,
                    ),
                ]
                .spacing(theme.spacing().lg)
                .align_y(iced::Alignment::Center),
                primitives::caption(
                    "number_input_disabled(value, step, suffix, format, theme) | number_input_disabled_styled(value, step, suffix, format, style, theme) — value in text_disabled, frame fill x0.6, both steppers on_press: None. Left: default (Inline); right: --number-style.",
                    theme,
                ),
                // French localization example for `number_input_with_format`
                // — fr-FR groups thousands with a narrow no-break space and
                // uses `,` for the decimal point (see `NumberFormat`'s doc).
                iced::widget::row![
                    primitives::number_input_with_format(
                        1234.5,
                        0.0,
                        5000.0,
                        0.5,
                        Some(" px".to_string()),
                        &primitives::NumberFormat::new(',', Some('\u{202f}')),
                        |_| Message::Noop,
                        theme,
                    ),
                    primitives::caption("→ \"1 234,5 px\" (fr-FR)", theme),
                ]
                .spacing(theme.spacing().md)
                .align_y(iced::Alignment::Center),
                primitives::body("All three styles, side by side", theme),
                iced::widget::row![
                    primitives::number_input_styled(
                        40.0,
                        0.0,
                        100.0,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        |_| Message::Noop,
                        NumberInputStyle::Inline,
                        theme,
                    ),
                    primitives::number_input_styled(
                        40.0,
                        0.0,
                        100.0,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        |_| Message::Noop,
                        NumberInputStyle::MacOs,
                        theme,
                    ),
                    primitives::number_input_styled(
                        40.0,
                        0.0,
                        100.0,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        |_| Message::Noop,
                        NumberInputStyle::Ios,
                        theme,
                    ),
                ]
                .spacing(theme.spacing().lg)
                .align_y(iced::Alignment::Center),
                primitives::body("Disabled ends (at min, at max)", theme),
                iced::widget::row![
                    primitives::number_input_styled(
                        0.0,
                        0.0,
                        100.0,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        |_| Message::Noop,
                        number_style,
                        theme,
                    ),
                    primitives::number_input_styled(
                        100.0,
                        0.0,
                        100.0,
                        4.0,
                        Some("px".to_string()),
                        &primitives::NumberFormat::default(),
                        |_| Message::Noop,
                        number_style,
                        theme,
                    ),
                ]
                .spacing(theme.spacing().lg)
                .align_y(iced::Alignment::Center),
                primitives::caption(
                    "At min the − ghost button dims (on_press: None); at max the + does. Same NumberInputStyle as the demo above (--number-style).",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Color Picker
        components::section(
            "Color Picker",
            column![
                components::color_picker(
                    &state.color_value,
                    &state.color_presets,
                    Message::ColorChanged,
                    theme,
                ),
                primitives::caption("color_picker(current, presets, on_change, theme)", theme,),
                components::color_picker_disabled::<Message>(
                    &state.color_value,
                    &state.color_presets,
                    theme,
                ),
                primitives::caption(
                    "color_picker_disabled(current, presets, theme) — swatches dimmed and inert, active ring kept at x0.6, hex field via text_field_disabled.",
                    theme,
                ),
                components::color_picker_disabled::<Message>(
                    "#4D8FEB",
                    &LIGHT_PRESETS,
                    theme,
                ),
                primitives::caption(
                    "Dimmed light presets (#F5F5F7, #D9DCE3) keep a 3:1 outline on a light card.",
                    theme,
                ),
                iced::widget::container(components::color_picker(
                    &state.color_value,
                    &state.color_presets,
                    Message::ColorChanged,
                    theme,
                ))
                .width(130.0),
                primitives::caption(
                    "In 130 px: the swatches wrap and the hex field goes under them (components::first_fit). Every inactive swatch has a 1px border_subtle outline; color_swatch(preset, active, on_press, theme) draws one alone.",
                    theme,
                ),
                primitives::caption(
                    "One frame only: the hex field is a bare text_field with no icon or button of its own, and the swatch buttons sit beside it, not nested inside its frame.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Editable List
        components::section(
            "Editable List",
            column![
                components::editable_list(
                    &state.list_items,
                    Arc::new(Message::ListItemChanged),
                    Message::ListItemAdded,
                    Arc::new(Message::ListItemRemoved),
                    theme,
                ),
                primitives::caption(
                    "editable_list(items, on_changed, on_added, on_removed, theme)",
                    theme,
                ),
                primitives::caption(
                    "One frame only: each row's remove button sits beside its text_field, not nested inside its frame.",
                    theme,
                ),
                // French localization example for `editable_list_with_labels`.
                components::editable_list_with_labels(
                    &state.list_items,
                    Arc::new(Message::ListItemChanged),
                    Message::ListItemAdded,
                    Arc::new(Message::ListItemRemoved),
                    &components::EditableListLabels::new("Ajouter un élément"),
                    theme,
                ),
                primitives::caption(
                    "editable_list_with_labels(items, on_changed, on_added, on_removed, &EditableListLabels::new(\"Ajouter un élément\"), theme) — fr-FR example",
                    theme,
                ),
                // Rows with a status: what each row says comes from its text.
                components::editable_list_with_status(
                    &state.status_list_items,
                    &state
                        .status_list_items
                        .iter()
                        .map(|item| list_item_status(item))
                        .collect::<Vec<_>>(),
                    Arc::new(Message::StatusListItemChanged),
                    Message::StatusListItemAdded,
                    Arc::new(Message::StatusListItemRemoved),
                    &components::EditableListLabels::default(),
                    theme,
                ),
                primitives::caption(
                    "editable_list_with_status(items, &[ListItemStatus], on_changed, on_added, on_removed, &EditableListLabels, theme) — a Warning keeps the field and adds a caption under the row; an Error also puts the field in its error style. Rows past the end of the slice are Normal.",
                    theme,
                ),
                components::editable_list_disabled::<Message>(
                    &state.list_items.iter().take(2).cloned().collect::<Vec<_>>(),
                    &components::EditableListLabels::default(),
                    theme,
                ),
                primitives::caption(
                    "editable_list_disabled(items, &EditableListLabels, theme) — text_field_disabled rows, disabled remove buttons and add button (button_with_icon_disabled); nothing is a Tab stop.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Time Field — `--time-field-style 1|2|3` (`Inline`,
        // `Stepper` default, `Segmented`; see that enum's own doc). The first row
        // (24h) is `time_field_select`'s target index 0 — see
        // `FormControlsState::time_field_24h`'s doc — so it must stay the
        // first `time_field` instance in this section.
        components::section(
            "Time Field",
            column![
                primitives::body("24h", theme),
                primitives::time_field_styled(
                    state.time_field_24h,
                    false,
                    15,
                    &ampm_labels,
                    Message::TimeField24hChanged,
                    time_field_style,
                    theme,
                ),
                primitives::body("12h (AM/PM)", theme),
                primitives::time_field_styled(
                    state.time_field_12h,
                    true,
                    15,
                    &ampm_labels,
                    Message::TimeField12hChanged,
                    time_field_style,
                    theme,
                ),
                primitives::body("Placeholder (None)", theme),
                primitives::time_field_styled(
                    state.time_field_none,
                    false,
                    15,
                    &ampm_labels,
                    Message::TimeFieldNoneChanged,
                    time_field_style,
                    theme,
                ),
                primitives::body("Disabled", theme),
                primitives::time_field_disabled_styled(
                    Some((22, 30)),
                    false,
                    &ampm_labels,
                    time_field_style,
                    theme,
                ),
                primitives::caption(
                    "time_field_styled(value, hour12, step_minutes, labels, on_change, style, theme) — style from --time-field-style 1|2|3 (Inline, Stepper default, Segmented). time_field/time_field_disabled keep the old signature shape and render TimeFieldStyle::default() (Stepper).",
                    theme,
                ),
                primitives::caption(
                    "Keyboard: Tab reaches the first segment (hour), \u{2190}/\u{2192} move between \
                     segments, Tab/Shift+Tab at the last/first segment move out to the next/previous \
                     widget on the page, \u{2191}/\u{2193} or the mouse wheel step the selected segment \
                     (the hour wraps on its own; the minute step moves the time of day, so 19:45 \
                     \u{2191} is 20:00, 00:00 \u{2193} is 23:45 and 12h AM/PM follows; with no \
                     segment selected the stepper chevrons do the same), typing digits enters a value with auto-advance, a/p sets AM/PM, \
                     Escape drops the selection. --time-field-select hour|minute|ampm (combine with \
                     --page form-controls) starts the 24h row above focused with that segment \
                     selected, for a deterministic screenshot.",
                    theme,
                ),
            ]
            .spacing(theme.spacing().sm),
            theme,
        ),
        // Last on the page, so the indices the captions above name stay.
        toggle_pill_section(state, theme),
        slider_field_section(state, theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

/// A tagged toggle row (with and without a description) and the
/// toggle pill off, on, disabled and with a tooltip, all on the page's
/// one toggle value.
fn toggle_pill_section<'a>(
    state: &'a FormControlsState,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let on = state.toggle_value;
    components::section(
        "Toggle Pill and Tagged Toggle",
        column![
            primitives::toggle_with_tag(
                "Verified publisher",
                "Advanced",
                None,
                on,
                Message::ToggleChanged,
                theme,
            ),
            primitives::toggle_with_tag(
                "Sandboxed apps only",
                "Advanced",
                Some("Apps that run apart from the rest of the system"),
                on,
                Message::ToggleChanged,
                theme,
            ),
            primitives::toggle_disabled_with_tag(
                "Hide installed apps",
                "Advanced",
                None,
                true,
                theme
            ),
            primitives::caption(
                "toggle_with_tag(label, tag, description, is_enabled, on_toggle, theme) — the \
                 tag a neutral badge on the label's line; toggle_disabled_with_tag keeps it",
                theme,
            ),
            iced::widget::row![
                primitives::toggle_pill(
                    IconName::Star,
                    "Editors' picks",
                    on,
                    Message::ToggleChanged,
                    Some("A selection by the editors, not a guarantee"),
                    theme,
                ),
                primitives::toggle_pill(
                    IconName::Star,
                    "Editors' picks",
                    !on,
                    Message::ToggleChanged,
                    None,
                    theme,
                ),
                primitives::toggle_pill_disabled(
                    IconName::Star,
                    "Editors' picks",
                    true,
                    None,
                    theme
                ),
            ]
            .spacing(theme.spacing().sm)
            .align_y(iced::Alignment::Center),
            primitives::caption(
                "toggle_pill(icon, label, on, on_toggle, tooltip, theme) (+ toggle_pill_disabled) \
                 — a press, Enter or Space toggles; on takes the accent; one Tab stop",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

/// A slider over a useful range and a number field that can go past it, up
/// to hard bounds: in range, past the slider, refused, open, disabled.
fn slider_field_section<'a>(
    state: &'a FormControlsState,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let rows = state.slider_fields.iter().enumerate().map(|(index, demo)| {
        column![
            primitives::caption(SLIDER_FIELD_DEMOS[index].0, theme),
            components::slider_with_field(
                &demo.state,
                slider_field_config(index, demo.value),
                move |event| Message::SliderField(index, event),
                theme,
            ),
        ]
        .spacing(theme.spacing().xxs)
        .into()
    });
    components::section(
        "Slider and Field",
        column(rows)
            .push(primitives::caption(
                "slider_with_field(&state, SliderFieldConfig { value, slider_range, hard_min, hard_max, step, suffix, format, field_width, disabled }, on_event, theme) + slider_field_update — the slider commits at once; the field on Enter or when it loses the focus, Escape restores the value, \u{2191}/\u{2193} step within the hard bounds.",
                theme,
            ))
            .spacing(theme.spacing().sm),
        theme,
    )
}
