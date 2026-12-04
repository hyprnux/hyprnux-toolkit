//! `disclosure()`/`disclosure_group()` — general-purpose progressive
//! disclosure for body content (a settings sub-section, a FAQ answer, an
//! expandable detail block). Distinct from `layout::nav_group_header`
//! (sidebar nav rows, ghost-button styled at `text_tertiary`) and the
//! Navigation showcase page's accordion demo built from it — that pattern
//! stays as-is for nav trees; this one is for content, styled with
//! `heading_small`/`body`-scale text rather than nav's label treatment, and
//! is reused rather than duplicated here: both follow the same "caller owns
//! the expanded state" convention (`Option<usize>` for single-open), so an
//! app can freely choose either for a given tree.

use iced::widget::{button as iced_button, column, row, Space};
use iced::{Element, Length};

use crate::components::focus::focusable;
use crate::icons::{icon_text, IconName};
use crate::primitives::text::{heading, recessed_legible_text};
use crate::theme::{ButtonVariant, HeadingLevel, HyprnuxTheme, SurfaceLevel};

/// A single collapsible section: a clickable header (chevron + title) that
/// reveals `body`, indented `spacing().lg` (24px), when `expanded`. State is
/// owned by the caller — same convention as `nav_group_header`'s accordion
/// demo — so a caller can build single-open (`disclosure_group`) or
/// independent multi-open behavior on top without this component owning
/// any of its own.
///
/// The header is keyboard-focusable via
/// [`crate::components::focus::focusable`]: Tab/Shift+Tab
/// traversal, a drawn `border_focus` ring at the same
/// `radii_for(SurfaceLevel::Regular)` radius its `Ghost` button style
/// renders at, and `Enter`/`Space` activating `on_toggle`.
pub fn disclosure<'a, Message: Clone + 'a>(
    title: &str,
    expanded: bool,
    on_toggle: Message,
    body: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let text_color = theme.colors().text_secondary;
    let chevron = if expanded {
        IconName::CaretDown
    } else {
        IconName::CaretRight
    };

    let header_content: Element<'a, Message> = row![
        icon_text(chevron, theme.sizing().icon_small).style(theme.text_style(text_color)),
        heading(title, HeadingLevel::Small, theme),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center)
    .into();
    let header_content = recessed_legible_text(header_content, theme);

    let activate = on_toggle.clone();
    let header = iced_button(header_content)
        .width(Length::Fill)
        .padding([theme.spacing().xxs, 0.0])
        .style(theme.button_style(ButtonVariant::Ghost))
        .on_press(on_toggle);
    let header = focusable(
        header,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    );

    let mut col = column![header]
        .spacing(theme.spacing().xxs)
        .width(Length::Fill);
    if expanded {
        col =
            col.push(row![Space::new().width(theme.spacing().lg), body.into()].width(Length::Fill));
    }
    col.into()
}

/// Accordion built from [`disclosure`]: single-open, matching the same
/// "state managed by the caller, not the component" convention as the
/// Navigation page's `nav_group_header`-based accordion demo. This function
/// owns no state itself — it renders `items` against the caller's
/// `expanded: Option<usize>` and calls `on_toggle(idx)` to resolve each
/// header's click message, the same eager-resolution pattern
/// `primitives::radio_group` uses.
pub fn disclosure_group<'a, Message: Clone + 'a>(
    items: Vec<(&'a str, Element<'a, Message>)>,
    expanded: Option<usize>,
    on_toggle: impl Fn(usize) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut col = column![].spacing(theme.spacing().xs);
    for (idx, (title, body)) in items.into_iter().enumerate() {
        let is_expanded = expanded == Some(idx);
        col = col.push(disclosure(title, is_expanded, on_toggle(idx), body, theme));
    }
    col.into()
}
