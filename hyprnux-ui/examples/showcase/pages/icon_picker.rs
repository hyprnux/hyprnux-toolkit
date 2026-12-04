//! Option picker with icons: a default-app chooser whose rows
//! carry an app icon — a decoded raster, an SVG, a Phosphor glyph, and one
//! row with none — the shape `hyprnux-settings`' default-apps page uses.
//! Shown on the Selection page; `--picker-open` opens it.

use std::sync::LazyLock;

use iced::widget::{column, container, image, svg};
use iced::{Element, Length, Task};

use hyprnux_ui::components::{
    focus_search, option_picker, option_picker_update, section, OptionGroup, OptionIcon,
    OptionPickerConfig, OptionPickerEvent, OptionPickerOutcome, OptionPickerState, OptionRow,
    OptionRowStyle,
};
use hyprnux_ui::icons::IconName;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

const KEY: &str = "showcase-icon-picker";

/// A raster "app icon": a rounded square with a vertical gradient, built in
/// memory so the demo ships no image file. Built once: a handle made per
/// frame would upload a new texture every frame.
static RASTER_ICON: LazyLock<image::Handle> = LazyLock::new(|| {
    const SIZE: u32 = 48;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (dx, dy) = (x.min(SIZE - 1 - x), y.min(SIZE - 1 - y));
            let corner = dx < 10 && dy < 10 && (10 - dx).pow(2) + (10 - dy).pow(2) > 100;
            let t = y as f32 / SIZE as f32;
            pixels.extend_from_slice(&[
                (230.0 - 90.0 * t) as u8,
                (110.0 + 40.0 * t) as u8,
                40,
                if corner { 0 } else { 255 },
            ]);
        }
    }
    image::Handle::from_rgba(SIZE, SIZE, pixels)
});

/// An SVG "app icon".
static SVG_ICON: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg::Handle::from_memory(
        br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">
  <circle cx="24" cy="24" r="22" fill="#4D8FEB"/>
  <circle cx="24" cy="24" r="12" fill="none" stroke="#FFFFFF" stroke-width="5"/>
  <circle cx="24" cy="24" r="4" fill="#FFFFFF"/>
</svg>"##
            .as_slice(),
    )
});

#[derive(Debug)]
pub struct IconPickerState {
    picker: OptionPickerState,
    value: &'static str,
}

impl IconPickerState {
    pub fn new(open: bool) -> Self {
        Self {
            picker: OptionPickerState {
                open,
                ..OptionPickerState::default()
            },
            value: "orange",
        }
    }
}

fn groups() -> Vec<OptionGroup<&'static str>> {
    vec![OptionGroup::new(
        "Installed",
        vec![
            OptionRow::new("orange", "Orange Browser")
                .leading(OptionIcon::Image(RASTER_ICON.clone())),
            OptionRow::new("target", "Target Browser")
                .leading(OptionIcon::Svg(SVG_ICON.clone()))
                .secondary("Flatpak"),
            OptionRow::new("globe", "Web Viewer").leading(OptionIcon::Glyph(IconName::Globe)),
            OptionRow::new("other", "Other…"),
        ],
    )]
}

fn config<'a>(
    groups: &'a [OptionGroup<&'static str>],
    value: &'a &'static str,
) -> OptionPickerConfig<'a, &'static str> {
    OptionPickerConfig::new(groups, Some(value), "Choose…", "Search", "No match", KEY)
        .row_style(OptionRowStyle::Name)
}

pub fn update(state: &mut IconPickerState, event: OptionPickerEvent) -> Task<Message> {
    let groups = groups();
    match option_picker_update(&mut state.picker, &config(&groups, &state.value), event) {
        OptionPickerOutcome::Picked(picked) => {
            state.value = picked;
            Task::none()
        }
        OptionPickerOutcome::Opened => focus_search(KEY),
        OptionPickerOutcome::None => Task::none(),
    }
}

pub fn view<'a>(state: &'a IconPickerState, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let groups = groups();
    let picker = option_picker(
        &state.picker,
        config(&groups, &state.value),
        Message::IconPicker,
        theme,
    );
    section(
        "Option Picker — With Icons",
        column![
            container(picker).width(Length::Fixed(320.0)),
            primitives::caption(
                "OptionRow::leading(OptionIcon::Image | Svg | Glyph): the icon before the label, \
                 at icon_medium, and before the chosen label in the closed trigger; a row with \
                 none keeps the room so labels line up.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
