use iced::widget::{row, rule, text};
use iced::Element;

use crate::theme::HyprnuxTheme;

/// Horizontal divider line styled with border_subtle color.
pub fn divider<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;
    rule::horizontal(1)
        .style(move |_theme: &iced::Theme| rule::Style {
            color,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        })
        .into()
}

/// Vertical divider line styled with border_subtle color.
pub fn divider_vertical<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;
    rule::vertical(1)
        .style(move |_theme: &iced::Theme| rule::Style {
            color,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        })
        .into()
}

/// Horizontal divider with a centered text label.
pub fn divider_labeled<'a, Message: 'a>(
    label: &'a str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;
    let rule_style = move |_theme: &iced::Theme| rule::Style {
        color,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    };

    row![
        rule::horizontal(1).style(rule_style),
        text(label)
            .font(theme.fonts().small)
            .size(theme.typography().label)
            .style(theme.text_style(theme.colors().text_secondary)),
        rule::horizontal(1).style(move |_theme: &iced::Theme| rule::Style {
            color,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        }),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center)
    .into()
}
