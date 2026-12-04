//! Inline alerts: an icon, a message, and an optional dismiss or action.

use super::*;

/// Alert visual variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertVariant {
    Success,
    Warning,
    Danger,
    Info,
}

impl AlertVariant {
    fn color(&self, theme: &HyprnuxTheme) -> iced::Color {
        match self {
            Self::Success => theme.colors().success,
            Self::Warning => theme.colors().warning,
            Self::Danger => theme.colors().danger,
            Self::Info => theme.colors().info,
        }
    }
}

/// Inline alert banner with icon and optional dismiss.
pub fn alert<'a, Message: Clone + 'a>(
    icon: IconName,
    message: &str,
    variant: AlertVariant,
    on_dismiss: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color = variant.color(theme);

    let mut content = row![
        icon_text(icon, theme.sizing().icon_medium).style(theme.text_style(color)),
        text(message.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary))
            .width(Length::Fill),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);

    if let Some(dismiss) = on_dismiss {
        let btn_style = theme.button_style(ButtonVariant::Ghost);
        let activate = dismiss.clone();
        content = content.push(focusable(
            iced_button(icon_text(IconName::X, theme.sizing().icon_small))
                .padding(theme.spacing().xxs)
                .style(btn_style)
                .on_press(dismiss),
            Some(activate),
            button_ring_radius(theme),
            theme,
        ));
    }

    alert_frame(content, color, theme)
}

/// The alert's box: a banner in the variant's colour, so its
/// padding reads as the banner's own and not as an indent from the rows
/// around it.
fn alert_frame<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    color: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = alert_frame_style(color, theme);
    container(content)
        .width(Length::Fill)
        .padding(theme.spacing().sm)
        .style(move |_| style)
        .into()
}

/// [`alert_frame`]'s fill: `color` at [`ALERT_FILL_ALPHA_DARK`] or
/// [`ALERT_FILL_ALPHA_LIGHT`], with the theme's medium radius.
pub(super) fn alert_frame_style(color: Color, theme: &HyprnuxTheme) -> container::Style {
    let alpha = if theme.is_dark() {
        ALERT_FILL_ALPHA_DARK
    } else {
        ALERT_FILL_ALPHA_LIGHT
    };
    container::Style {
        background: Some(Color { a: alpha, ..color }.into()),
        border: Border {
            radius: theme.radii().medium.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// Alert with an action button.
pub fn alert_action<'a, Message: Clone + 'a>(
    icon: IconName,
    message: &str,
    variant: AlertVariant,
    action_label: &str,
    on_action: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color = variant.color(theme);
    let btn_style = theme.button_style(ButtonVariant::Ghost);
    let activate = on_action.clone();

    let content = row![
        icon_text(icon, theme.sizing().icon_medium).style(theme.text_style(color)),
        text(message.to_string())
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary))
            .width(Length::Fill),
        focusable(
            iced_button(
                text(action_label.to_string())
                    .font(theme.fonts().text)
                    .size(theme.typography().body)
                    .style(theme.text_style(color)),
            )
            .padding([theme.spacing().xxs, theme.spacing().xs])
            .style(btn_style)
            .on_press(on_action),
            Some(activate),
            button_ring_radius(theme),
            theme,
        ),
    ]
    .spacing(theme.spacing().sm)
    .align_y(iced::Alignment::Center);

    alert_frame(content, color, theme)
}
