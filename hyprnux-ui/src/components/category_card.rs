//! One category of a top level — a group of pages, of settings, of
//! anything that opens onto more — as a card: its icon, its title (with a
//! badge after it), one line of description and a quieter meta line ("12
//! pages"). For a grid of a handful to a few dozen categories in a
//! [`reflow_grid`](crate::components::reflow_grid()), where a nav entry says
//! too little.
//!
//! The whole card is one press area and one Tab stop (the press area is a
//! button under the content, as [`app_card`](crate::components::app_card())'s).
//! Every text slot is one line at a fixed height and the description is cut
//! with "…", so every card of a grid is [`category_card_height`] tall,
//! whatever its texts; a card with no description keeps the empty line.
//! The texts are the caller's: the card knows nothing of what it stands for.

use iced::widget::{column, container, row};
use iced::{Element, Length};

use crate::components::app_card::{one_line, under_press, AppCardOptions, Slot, Surface};
use crate::components::item_icon::{item_icon, item_icon_side, ItemIcon};
use crate::theme::{FontRole, HyprnuxTheme, SurfaceLevel};

/// What a [`category_card`] carries beyond its texts. Every field is off
/// by default, so a caller names only what it uses:
/// `CategoryCardOptions { highlighted: true, ..CategoryCardOptions::default() }`.
pub struct CategoryCardOptions<'a, Message> {
    /// After the title, which is cut before it: a `components::badge`, a
    /// `source_badge`.
    pub badge: Option<Element<'a, Message>>,
    /// QA: draws the hover fill without a pointer, as
    /// `AppCardOptions::highlighted` does for an app card.
    pub highlighted: bool,
}

impl<Message> Default for CategoryCardOptions<'_, Message> {
    fn default() -> Self {
        Self {
            badge: None,
            highlighted: false,
        }
    }
}

/// The card: `icon` at `icon_large` (a tile round it for a
/// [`ItemIcon::Tile`] or [`ItemIcon::Initial`]) at its start, then `title`
/// (heading size, semibold) with the options' badge after it,
/// `description` on one line cut with "…", and `meta` in the caption size.
/// Fills its width. One Tab stop sending `on_press`, with the hover and
/// press fills of [`app_card`](crate::components::app_card()).
pub fn category_card<'a, Message: Clone + 'a>(
    icon: impl Into<ItemIcon>,
    title: &str,
    description: Option<&str>,
    meta: &str,
    options: CategoryCardOptions<'a, Message>,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let CategoryCardOptions { badge, highlighted } = options;
    let colors = theme.colors();
    let icon = icon.into();
    let art = container(item_icon(&icon, theme.sizing().icon_large, theme))
        .center_x(Length::Fixed(art_side(theme)))
        .center_y(Length::Fixed(art_side(theme)));

    // The title is cut last: the badge after it keeps its room.
    let title = crate::primitives::text_ellipsis(title, theme)
        .size(Slot::Heading.size(theme))
        .font(theme.font_at_weight(FontRole::Text, theme.typography().weights.semibold))
        .color(colors.text_primary)
        .width(Length::Shrink);
    let mut title = crate::primitives::share_row()
        .lead(title, 0.0)
        .spacing(theme.spacing().xs);
    if let Some(badge) = badge {
        title = title.push(badge);
    }
    let words = column![
        container(title)
            .height(Length::Fixed(title_line(theme)))
            .clip(true)
            .align_y(iced::Alignment::Center),
        one_line(
            description.unwrap_or_default().to_string(),
            Slot::Body,
            colors.text_secondary,
            theme,
        ),
        one_line(meta.to_string(), Slot::Caption, colors.text_tertiary, theme),
    ]
    .spacing(theme.spacing().xxs)
    .width(Length::Fill);

    let body = container(
        row![art, words]
            .spacing(theme.spacing().md)
            .align_y(iced::Alignment::Center),
    )
    .padding(theme.spacing().md)
    .width(Length::Fill);

    let radius = theme.radii_for(SurfaceLevel::Regular);
    let surface = Surface::of(theme, highlighted);
    under_press(
        body.into(),
        AppCardOptions::default(),
        on_press,
        move |status| surface.style(status, radius),
        radius,
        theme,
    )
}

/// Every [`category_card`]'s height at the theme's text size: its padding
/// round the taller of its icon and its three lines. For a caller that
/// works out how many rows of cards fit (with
/// [`reflow_grid_columns`](crate::components::reflow_grid_columns) for the
/// columns).
pub fn category_card_height(theme: &HyprnuxTheme) -> f32 {
    let lines = title_line(theme)
        + Slot::Body.height(theme)
        + Slot::Caption.height(theme)
        + 2.0 * theme.spacing().xxs;
    lines.max(art_side(theme)) + 2.0 * theme.spacing().md
}

/// The icon's box: a large glyph's tile.
fn art_side(theme: &HyprnuxTheme) -> f32 {
    let tile = ItemIcon::Initial(String::new());
    item_icon_side(&tile, theme.sizing().icon_large, theme)
}

/// The title line holds the title and its badge: the taller of the two.
fn title_line(theme: &HyprnuxTheme) -> f32 {
    Slot::Heading.height(theme).max(theme.sizing().badge_height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::IconName;
    use crate::internal::test_support::{renderer, Stops};
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::Tree;
    use iced::Size;

    fn laid_out(element: &mut Element<'_, ()>, width: f32) -> (Tree, layout::Node) {
        crate::fonts::load_vendored_for_tests();
        let mut tree = Tree::new(&*element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(width, 1000.0)),
        );
        (tree, node)
    }

    /// Every card is one height, whatever its texts: a long description is
    /// cut to one line, none keeps the line, a badge fits the title line.
    #[test]
    fn every_card_is_one_height() {
        let theme = HyprnuxTheme::new(true);
        let tile = ItemIcon::Tile {
            icon: IconName::Palette,
            tint: theme.colors().accent,
        };
        let long = "Réseau, matériel, comptes, sécurité, langue, heure et tout le reste du système";
        let cards: Vec<Element<'static, ()>> = vec![
            category_card(
                tile.clone(),
                "Personnalisation",
                Some("Apparence et bureau"),
                "17 pages",
                CategoryCardOptions::default(),
                (),
                &theme,
            ),
            category_card(
                tile,
                "Système",
                Some(long),
                "22 pages",
                CategoryCardOptions {
                    highlighted: true,
                    ..CategoryCardOptions::default()
                },
                (),
                &theme,
            ),
            category_card(
                ItemIcon::Initial("Nimbus Sync".into()),
                "Nimbus Sync",
                None,
                "3 pages · com.nimbus",
                CategoryCardOptions {
                    badge: Some(crate::components::badge(
                        "Non vérifiée",
                        crate::tokens::colors::SemanticColor::Warning,
                        &theme,
                    )),
                    ..CategoryCardOptions::default()
                },
                (),
                &theme,
            ),
        ];
        for mut card in cards {
            let (_, node) = laid_out(&mut card, 360.0);
            assert_eq!(node.size().height, category_card_height(&theme));
        }
    }

    /// The whole card is one Tab stop, highlighted or not.
    #[test]
    fn a_card_is_one_tab_stop() {
        let theme = HyprnuxTheme::new(true);
        for highlighted in [false, true] {
            let mut card: Element<'static, ()> = category_card(
                IconName::GearSix,
                "Système",
                None,
                "22 pages",
                CategoryCardOptions {
                    highlighted,
                    ..CategoryCardOptions::default()
                },
                (),
                &theme,
            );
            let (mut tree, node) = laid_out(&mut card, 360.0);
            let mut stops = Stops(0);
            card.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &renderer(), &mut stops);
            assert_eq!(stops.0, 1);
        }
    }

    /// A highlighted card draws its hover fill with no pointer on it.
    #[test]
    fn a_highlighted_card_draws_its_hover_fill_at_rest() {
        use iced::widget::button::Status;
        let theme = HyprnuxTheme::new(true);
        let fill = |highlighted, status| {
            Surface::of(&theme, highlighted)
                .style(status, 0.0)
                .background
        };
        assert_eq!(fill(true, Status::Active), fill(false, Status::Hovered));
        assert_ne!(fill(false, Status::Active), fill(false, Status::Hovered));
    }
}
