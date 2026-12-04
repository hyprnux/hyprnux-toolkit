//! A chip that opens a page: its icon, its name and a quieter word after
//! it (where the page lives). A row of them is a short list of places to
//! go back to — the last pages opened — above a top level's own entries.

use iced::widget::{container, row};
use iced::{Element, Length};

use crate::components::focus::focusable;
use crate::components::item_icon::{item_icon, item_icon_side, ItemIcon};
use crate::theme::{ButtonVariant, HyprnuxTheme, SurfaceLevel};

/// The chip: `icon` at `icon_small` (a tile round it for
/// [`ItemIcon::Tile`]/[`ItemIcon::Initial`]), `label` in the body size,
/// `detail` after it in the caption size and the secondary ink, on the
/// secondary button's fill. As wide as its texts; lay a set of them out in
/// a row that wraps (`row(chips).wrap()`). One Tab stop sending `on_press`.
pub fn page_chip<'a, Message: Clone + 'a>(
    icon: impl Into<ItemIcon>,
    label: &str,
    detail: Option<&str>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let icon = icon.into();
    let glyph = theme.sizing().icon_small;
    let mut content = row![
        container(item_icon(&icon, glyph, theme))
            .center_x(Length::Fixed(item_icon_side(&icon, glyph, theme))),
        iced::widget::text(label.to_string())
            .font(theme.label_font())
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_primary)),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);
    if let Some(detail) = detail {
        content = content.push(crate::primitives::caption_secondary(detail, theme));
    }
    let activate = on_press.clone();
    let button = iced::widget::button(content)
        .padding([theme.spacing().xxs, theme.spacing().sm])
        .style(theme.button_style(ButtonVariant::Secondary))
        .on_press(on_press);
    focusable(
        button,
        Some(activate),
        theme.radii_for(SurfaceLevel::Regular),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::focus::FocusIndex;
    use crate::icons::IconName;
    use crate::internal::test_support::{key, Harness};
    use iced::keyboard::key::Named;

    /// `chip`'s size laid out in a 600 × 200 px room.
    fn size_of(mut chip: Element<'static, usize>) -> iced::Size {
        let renderer = crate::internal::test_support::renderer();
        let mut tree = iced::advanced::widget::Tree::new(&chip);
        chip.as_widget_mut()
            .layout(
                &mut tree,
                &renderer,
                &iced::advanced::layout::Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(600.0, 200.0),
                ),
            )
            .size()
    }

    /// A chip is one Tab stop that Enter presses, shows its name and its
    /// detail, and is as wide as its texts: narrower than the room, wider
    /// with a detail, one height either way.
    #[test]
    fn a_page_chip_is_one_stop_as_wide_as_its_texts() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let chip = |detail: Option<&str>| page_chip(IconName::WifiHigh, "Wi-Fi", detail, 7, &theme);

        let mut stop = Harness::new(chip(Some("Network")));
        assert_eq!(stop.stops(), 1);
        stop.operate(&mut FocusIndex::new(0));
        assert_eq!(stop.press(key(Named::Enter)), [7]);

        let shows = |text: &str| {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(600.0, 200.0),
                chip(Some("Network")),
            );
            ui.find(text).is_ok()
        };
        assert!(shows("Wi-Fi"));
        assert!(shows("Network"));

        let (bare, detailed) = (size_of(chip(None)), size_of(chip(Some("Network"))));
        assert!(detailed.width < 600.0, "{detailed:?}");
        assert!(detailed.width > bare.width, "{detailed:?} {bare:?}");
        assert_eq!(detailed.height, bare.height);
    }
}
