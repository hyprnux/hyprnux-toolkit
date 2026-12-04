//! Toggle rows and the bare switch.

use iced::widget::{column, row, text, toggler as iced_toggler};
use iced::{Element, Length};

use crate::components::focus::focusable;
use crate::theme::HyprnuxTheme;

/// Toggle switch with label and optional description.
/// Renders as a full-width row: `[label + description | toggler]`.
pub fn toggle<'a, Message: Clone + 'a>(
    label: &'a str,
    description: Option<&'a str>,
    is_enabled: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_impl(label, None, description, is_enabled, on_toggle, theme)
}

/// [`toggle`] with `tag` (« Advanced ») after its label, as a neutral badge
/// like `components::source_badge`, on the label's line even with a
/// description under it: a setting only one level of the interface shows.
pub fn toggle_with_tag<'a, Message: Clone + 'a>(
    label: &'a str,
    tag: &'a str,
    description: Option<&'a str>,
    is_enabled: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_impl(label, Some(tag), description, is_enabled, on_toggle, theme)
}

fn toggle_impl<'a, Message: Clone + 'a>(
    label: &'a str,
    tag: Option<&'a str>,
    description: Option<&'a str>,
    is_enabled: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.toggler_style();

    let label_col = setting_text(label, tag, description, false, theme);

    // Enter/Space while focused flips the same way a real click would.
    let activate = on_toggle(!is_enabled);
    let toggler = iced_toggler(is_enabled)
        .on_toggle(on_toggle)
        .size(theme.sizing().toggle_size)
        .style(style);

    row![
        label_col.width(Length::Fill),
        focusable(toggler, Some(activate), theme.radii().pill, theme),
    ]
    .spacing(theme.spacing().md)
    .align_y(iced::Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// A visually disabled toggle row (no `on_toggle`), for demoing/using the
/// `Status::Disabled` styling.
pub fn toggle_disabled<'a, Message: Clone + 'a>(
    label: &'a str,
    description: Option<&'a str>,
    is_enabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_disabled_impl(label, None, description, is_enabled, theme)
}

/// [`toggle_disabled`] keeping its [`toggle_with_tag`] tag: a row a
/// condition turns off keeps saying which level shows it.
pub fn toggle_disabled_with_tag<'a, Message: Clone + 'a>(
    label: &'a str,
    tag: &'a str,
    description: Option<&'a str>,
    is_enabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_disabled_impl(label, Some(tag), description, is_enabled, theme)
}

fn toggle_disabled_impl<'a, Message: Clone + 'a>(
    label: &'a str,
    tag: Option<&'a str>,
    description: Option<&'a str>,
    is_enabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.toggler_style();

    let label_col = setting_text(label, tag, description, true, theme);

    row![
        label_col.width(Length::Fill),
        iced_toggler(is_enabled)
            .on_toggle_maybe(None::<fn(bool) -> Message>)
            .size(theme.sizing().toggle_size)
            .style(style),
    ]
    .spacing(theme.spacing().md)
    .align_y(iced::Alignment::Center)
    .width(Length::Fill)
    .into()
}

/// A toggle row's label and optional description, in the setting roles
/// ([`HyprnuxTheme::setting_label`] over
/// [`HyprnuxTheme::setting_description`]).
fn setting_text<'a, Message: 'a>(
    label: &'a str,
    tag: Option<&'a str>,
    description: Option<&'a str>,
    inactive: bool,
    theme: &HyprnuxTheme,
) -> iced::widget::Column<'a, Message> {
    let role = theme.setting_label(inactive);
    let label = text(label)
        .font(role.font)
        .size(role.size)
        .style(theme.text_style(role.color));
    let line: Element<'a, Message> = match tag {
        Some(tag) => row![label, crate::components::source_badge(tag, None, theme)]
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center)
            .into(),
        None => label.into(),
    };
    let mut column = column![line].spacing(theme.setting_description_gap());
    if let Some(desc) = description {
        let role = theme.setting_description(inactive);
        column = column.push(
            text(desc)
                .font(role.font)
                .size(role.size)
                .style(theme.text_style(role.color)),
        );
    }
    column
}

/// A bare switch — the same size and style as [`toggle`]'s, with no label
/// and shrink-sized, for a caller that lays out its own label (a list row's
/// trailing control, e.g. a VPN row's on/off). `on_toggle: None` renders the
/// disabled styling, the `on_press: None` convention `button` uses.
pub fn switch<'a, Message: Clone + 'a>(
    is_on: bool,
    on_toggle: Option<impl Fn(bool) -> Message + 'a>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let activate = on_toggle.as_ref().map(|on_toggle| on_toggle(!is_on));
    let toggler = iced_toggler(is_on)
        .on_toggle_maybe(on_toggle)
        .size(theme.sizing().toggle_size)
        .style(theme.toggler_style());

    focusable(toggler, activate, theme.radii().pill, theme)
}
