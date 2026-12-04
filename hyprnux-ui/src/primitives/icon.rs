use iced::Element;

use crate::icons::{icon_text, IconName};
use crate::theme::HyprnuxTheme;
use crate::tokens::colors::SemanticColor;

/// Render a Phosphor icon at the given size, in text_primary color.
pub fn icon<'a, Message: 'a>(
    name: IconName,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    icon_text(name, size)
        .style(theme.text_style(theme.colors().text_primary))
        .into()
}

/// Render a Phosphor icon with a semantic color.
pub fn icon_colored<'a, Message: 'a>(
    name: IconName,
    size: f32,
    color: SemanticColor,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let resolved = theme.colors().resolve(color);
    icon_text(name, size)
        .style(theme.text_style(resolved))
        .into()
}
