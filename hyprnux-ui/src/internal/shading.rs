use iced::widget::{container, Space};
use iced::{alignment, Background, Element, Length, Theme};

use crate::theme::HyprnuxTheme;

/// A 1px trailing-edge (right) hairline in `border_subtle` — the
/// pre-elevation-model separator this crate used before the recess shadow
/// existed. Backs `components::surfaces::RecessStyle::HairlineOnly`, a
/// showcase-only control sample kept for side-by-side comparison; no app
/// renders this by default.
pub(crate) fn hairline_edge<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;

    let strip = container(Space::new().width(Length::Fixed(1.0)).height(Length::Fill))
        .width(Length::Fixed(1.0))
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        });

    container(strip)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(alignment::Horizontal::Right)
        .into()
}

/// A full-size uniform darkening layer for `RecessStyle::Tint` — the
/// shipped recess-seam treatment. Composited between the recessed
/// surface's `Thin` glass and its content (nav items) in the existing
/// `stack!` (see `components::surfaces::recessed_styled`): a plain,
/// flat-alpha black fill, no offset or blur, at
/// `theme.recess_tint()` (8% dark / 6% light).
pub(crate) fn recess_tint<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.recess_tint();

    container(Space::new().width(Length::Fill).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        })
        .into()
}

/// A 1px top-edge highlight strip (white 10%) for `Elevation::Raised`
/// surfaces — the light catch that reads as "physically above the slab"
/// alongside the drop shadow. Stacked as the topmost layer over the
/// surface's content.
pub(crate) fn top_highlight<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.colors().highlight_top;

    let strip = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_theme: &Theme| container::Style {
            background: Some(Background::Color(color)),
            ..Default::default()
        });

    container(strip)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(alignment::Vertical::Top)
        .into()
}
