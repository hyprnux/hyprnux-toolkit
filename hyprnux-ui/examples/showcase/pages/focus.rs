use iced::widget::{column, row};
use iced::Element;

use hyprnux_ui::components;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    column![keyboard_shortcut_section(theme),]
        .spacing(theme.spacing().lg)
        .into()
}

fn keyboard_shortcut_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Keyboard Shortcuts",
        column![
            row![
                components::keyboard_shortcut(&["Ctrl", "S"], theme),
                primitives::caption("Save", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            row![
                components::keyboard_shortcut(&["Ctrl", "Shift", "P"], theme),
                primitives::caption("Command Palette", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            row![
                components::keyboard_shortcut(&["Alt", "Tab"], theme),
                primitives::caption("Switch Window", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            row![
                components::keyboard_shortcut(&["Esc"], theme),
                primitives::caption("Close / Cancel", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            row![
                components::keyboard_shortcut(&["Super", "1"], theme),
                primitives::caption("Workspace 1", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption("keyboard_shortcut(keys: &[&str], theme)", theme,),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}
