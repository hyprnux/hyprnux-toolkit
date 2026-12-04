use iced::widget::{column, row};
use iced::{Element, Length};

use hyprnux_ui::components;
use hyprnux_ui::primitives;
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

pub fn view<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    column![
        horizontal_section(theme),
        labeled_section(theme),
        vertical_section(theme),
    ]
    .spacing(theme.spacing().lg)
    .into()
}

fn horizontal_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Horizontal Divider",
        column![
            primitives::body("Content above the divider", theme),
            primitives::divider(theme),
            primitives::body("Content below the divider", theme),
            primitives::caption("divider(theme)", theme),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn labeled_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Labeled Divider",
        column![
            primitives::body("Content above", theme),
            primitives::divider_labeled("OR", theme),
            primitives::body("Content below", theme),
            primitives::divider_labeled("Section Break", theme),
            primitives::body("Next section", theme),
            primitives::caption("divider_labeled(label, theme)", theme),
        ]
        .spacing(theme.spacing().sm),
        theme,
    )
}

fn vertical_section<'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    components::section(
        "Vertical Divider",
        column![
            row![
                primitives::body("Left content", theme),
                iced::widget::container(primitives::divider_vertical(theme))
                    .height(Length::Fixed(40.0)),
                primitives::body("Right content", theme),
            ]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
            primitives::caption("divider_vertical(theme)", theme),
        ]
        .spacing(theme.spacing().md),
        theme,
    )
}
