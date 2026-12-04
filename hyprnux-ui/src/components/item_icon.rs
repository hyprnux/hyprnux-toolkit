//! What an entry shows as its icon — a nav entry, a card, a chip, a result
//! row: a bare glyph, a glyph on a tile of its own colour, or a name's
//! initial on the colour [`app_icon_fallback`](crate::components::app_icon_fallback)
//! gives it. One drawing for every entry that takes an [`ItemIcon`], so a
//! category reads the same in a rail, on its card and in a search result.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::container;
use iced::widget::text::LineHeight;
use iced::{Background, Border, Color, Element, Length};

use crate::icons::{icon_text, IconName};
use crate::theme::{HyprnuxTheme, SurfaceLevel};

/// What an entry shows as its icon. An [`IconName`] converts into
/// [`ItemIcon::Glyph`], so a plain glyph is passed as is.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemIcon {
    /// The glyph alone, in the entry's own ink.
    Glyph(IconName),
    /// The glyph on a rounded tile of `tint` (`tint::tile_colors`: opaque,
    /// softened in the dark theme, the glyph's ink at 3:1 on it), as
    /// [`nav_item_tinted`](crate::components::nav_item_tinted) draws it. For
    /// a third party's glyph on its name's own colour, pass
    /// [`app_icon_fill`](crate::components::app_icon_fill) as `tint`.
    Tile { icon: IconName, tint: Color },
    /// The name's initial on its own colour, as
    /// [`app_icon_fallback`](crate::components::app_icon_fallback) draws it:
    /// something with no icon of its own.
    Initial(String),
}

impl From<IconName> for ItemIcon {
    fn from(icon: IconName) -> Self {
        ItemIcon::Glyph(icon)
    }
}

/// `icon` at `glyph` px: a glyph in `text_primary`, or a tile
/// [`item_icon_side`] wide.
pub fn item_icon<'a, Message: 'a>(
    icon: &ItemIcon,
    glyph: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    item_icon_in(icon, glyph, theme.colors().text_primary, theme)
}

/// The side of the box [`item_icon`] draws at `glyph` px: the glyph alone
/// for [`ItemIcon::Glyph`], else its tile, the glyph with a margin all
/// round (`spacing.xxs`, `spacing.xs` from `icon_large` up).
pub fn item_icon_side(icon: &ItemIcon, glyph: f32, theme: &HyprnuxTheme) -> f32 {
    match icon {
        ItemIcon::Glyph(_) => glyph,
        ItemIcon::Tile { .. } | ItemIcon::Initial(_) => tile_side(glyph, theme),
    }
}

/// [`item_icon`] with a bare glyph in `ink` (a nav entry's own ink).
pub(crate) fn item_icon_in<'a, Message: 'a>(
    icon: &ItemIcon,
    glyph: f32,
    ink: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match icon {
        ItemIcon::Glyph(name) => icon_text(*name, glyph)
            .style(theme.text_style(ink))
            .line_height(LineHeight::Relative(1.0))
            .into(),
        ItemIcon::Tile { icon, tint } => tinted_tile(*icon, *tint, glyph, theme),
        ItemIcon::Initial(name) => {
            crate::components::app_icon_fallback(name, tile_side(glyph, theme), theme)
        }
    }
}

/// A tile's side around a `glyph`-px glyph.
pub(crate) fn tile_side(glyph: f32, theme: &HyprnuxTheme) -> f32 {
    glyph + 2.0 * tile_margin(glyph, theme)
}

/// The margin round a tile's glyph: `spacing.xs` for a large glyph (a
/// card's), `spacing.xxs` for a nav entry's.
fn tile_margin(glyph: f32, theme: &HyprnuxTheme) -> f32 {
    if glyph >= theme.sizing().icon_large {
        theme.spacing().xs
    } else {
        theme.spacing().xxs
    }
}

/// `icon_name` at `glyph` px on a rounded tile of `tint`
/// (`tint::tile_colors`), [`tile_side`] wide: `radii().small`, or the
/// `Regular` tier's radius round a large glyph.
pub(crate) fn tinted_tile<'a, Message: 'a>(
    icon_name: IconName,
    tint: Color,
    glyph: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let (fill, ink) = crate::tint::tile_colors(tint, theme);
    let side = tile_side(glyph, theme);
    let radius = if glyph >= theme.sizing().icon_large {
        theme.radii_for(SurfaceLevel::Regular)
    } else {
        theme.radii().small
    };
    container(
        icon_text(icon_name, glyph)
            .style(theme.text_style(ink))
            .line_height(LineHeight::Relative(1.0))
            .align_x(Horizontal::Center)
            .align_y(Vertical::Center),
    )
    .center_x(Length::Fixed(side))
    .center_y(Length::Fixed(side))
    .style(move |_theme: &iced::Theme| container::Style {
        background: Some(Background::Color(fill)),
        border: Border {
            radius: radius.into(),
            ..Border::default()
        },
        ..Default::default()
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile is the glyph with its margin all round, a larger one for a
    /// card's glyph; a bare glyph is its own size.
    #[test]
    fn a_tile_is_the_glyph_and_its_margin() {
        let theme = HyprnuxTheme::new(true);
        let (medium, large) = (theme.sizing().icon_medium, theme.sizing().icon_large);
        let (xxs, xs) = (theme.spacing().xxs, theme.spacing().xs);
        let tile = ItemIcon::Tile {
            icon: IconName::Palette,
            tint: theme.colors().accent,
        };
        assert_eq!(item_icon_side(&tile, medium, &theme), medium + 2.0 * xxs);
        assert_eq!(item_icon_side(&tile, large, &theme), large + 2.0 * xs);
        let initial = ItemIcon::Initial("Nimbus".into());
        assert_eq!(item_icon_side(&initial, medium, &theme), medium + 2.0 * xxs);
        assert_eq!(
            item_icon_side(&IconName::Palette.into(), medium, &theme),
            medium
        );
    }
}
