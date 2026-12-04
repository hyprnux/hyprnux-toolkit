//! `tile_grid` — a reflowing grid of selectable tiles: the caller's
//! preview on top, a one-line caption under it, the selected tile ringed in
//! the accent with a check after its caption. The grid owns everything but
//! the preview: the columns, the tile frame, hover and press fills, the
//! focus ring and Tab stop, the dimming. A caller maps its items onto it
//! and draws only what's specific to them (the Material You variants'
//! swatches in [`palette_variant_grid`](fn@crate::components::palette_variant_grid),
//! a folder's pictures in Settings).
//!
//! ```ignore
//! components::tile_grid(
//!     pictures.iter().map(|p| GridTile::new(p.handle.clone(), &p.name, p.path == current)).collect(),
//!     TileGridOptions { min_tile_width: 150.0, max_columns: 4 },
//!     |handle, _dimmed| picture_well(handle, theme_values),
//!     |handle| Message::Picked(..),
//!     theme,
//! )
//! ```
//!
//! Three entry points, the sibling-function convention of this crate:
//! - [`tile_grid`] — each tile is its own [`focusable`] Tab stop; a click,
//!   `Enter` or `Space` sends `on_select(item)`.
//! - [`tile_grid_disabled`] — the same tiles dimmed (the preview is told to
//!   dim itself), no button, no Tab stop.
//! - [`tile_grid_placeholder`] — the same geometry, inert but not dimmed,
//!   for while the items load, so the layout doesn't jump when they arrive.
//!
//! **Reflow.** Built on [`reflow_grid`](fn@super::reflow_grid): the
//! grid counts its columns on every layout pass, as many of at least
//! `min_tile_width` as fit, up to `max_columns`, and the arrow keys move
//! between tiles. Each tile is built once per `view`, from `preview(item,
//! dimmed)`.
//!
//! **Marks.** A tile can carry a [`TileMarker`] ([`GridTile::with_marker`]):
//! a small glyph that sets a dynamic picture or a slideshow apart from a
//! still photo. The grid draws it in the preview's top right corner, on
//! an opaque round ground so it reads on any picture; its label is the
//! glyph's tooltip.

use iced::widget::{button as iced_button, column, container, row, stack, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Shadow};

use crate::components::focus::focusable;
use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::icons::{icon_text, IconName};
use crate::primitives::count_badge::neutral_pill;
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

/// One tile: the caller's item (what the preview builder and `on_select`
/// read), its caption, whether it is the selected one, and its mark.
#[derive(Debug, Clone)]
pub struct GridTile<T> {
    pub item: T,
    pub label: String,
    pub selected: bool,
    pub marker: Option<TileMarker>,
}

impl<T> GridTile<T> {
    pub fn new(item: T, label: impl Into<String>, selected: bool) -> Self {
        Self {
            item,
            label: label.into(),
            selected,
            marker: None,
        }
    }

    /// The same tile with `marker` drawn on it.
    pub fn with_marker(mut self, marker: TileMarker) -> Self {
        self.marker = Some(marker);
        self
    }
}

/// What sets a tile's picture apart from a still photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileMarkerKind {
    /// A picture that changes by itself, of a sort the caller does not
    /// know or does not say.
    Dynamic,
    /// A picture that follows the light or dark theme.
    DynamicAppearance,
    /// A picture that changes with the time of day.
    DynamicTime,
    /// A picture that follows the sun (sunrise, sunset).
    DynamicSolar,
    /// A set of pictures shown in turn.
    Slideshow,
}

impl TileMarkerKind {
    fn icon(self) -> IconName {
        match self {
            Self::Dynamic | Self::DynamicAppearance => IconName::CircleHalfTilt,
            Self::DynamicTime => IconName::Clock,
            Self::DynamicSolar => IconName::SunHorizon,
            Self::Slideshow => IconName::Slideshow,
        }
    }
}

/// A tile's mark: its kind (the glyph) and its label (the tooltip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileMarker {
    pub kind: TileMarkerKind,
    pub label: String,
}

impl TileMarker {
    pub fn new(kind: TileMarkerKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
        }
    }
}

/// How the grid reflows: the narrowest a tile gets before a column is
/// dropped, and the most columns. The default (168px, 3) is the palette
/// variant grid's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileGridOptions {
    pub min_tile_width: f32,
    pub max_columns: usize,
}

impl Default for TileGridOptions {
    fn default() -> Self {
        Self {
            min_tile_width: 168.0,
            max_columns: 3,
        }
    }
}

/// Theme values a tile needs, captured once as `Copy` values for every
/// tile's style closure.
#[derive(Debug, Clone, Copy)]
struct Tokens {
    radius: f32,
    background: Color,
    border_color: Color,
    border_width: f32,
    shadow: Shadow,
    accent: Color,
    hover: Color,
    pressed: Color,
    text_primary: Color,
    text_secondary: Color,
    text_disabled: Color,
    check_size: f32,
    font_small: iced::Font,
    caption_size: f32,
    spacing_xs: f32,
    spacing_sm: f32,
    mark_icon: f32,
    mark_height: f32,
}

impl Tokens {
    fn capture(theme: &HyprnuxTheme) -> Self {
        // `surface_style`'s closure only reads values it captured from
        // `HyprnuxTheme`, so any `iced::Theme` resolves it.
        let base = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat)(&theme.iced_theme());
        let colors = theme.colors();
        Self {
            radius: theme.radii_for(SurfaceLevel::Regular),
            background: match base.background {
                Some(Background::Color(color)) => color,
                _ => colors.surface_overlay,
            },
            border_color: base.border.color,
            border_width: base.border.width,
            shadow: base.shadow,
            accent: colors.accent,
            hover: colors.hover_overlay,
            pressed: colors.pressed_overlay,
            text_primary: colors.text_primary,
            text_secondary: colors.text_secondary,
            text_disabled: colors.text_disabled,
            check_size: theme.sizing().icon_small,
            font_small: theme.fonts().small,
            caption_size: theme.typography().caption,
            spacing_xs: theme.spacing().xs,
            spacing_sm: theme.spacing().sm,
            mark_icon: theme.sizing().badge_icon,
            mark_height: theme.sizing().badge_height,
        }
    }
}

/// The mark's glyph, `size` square, line height 1.0 so it adds no height.
fn mark_glyph<'a>(kind: TileMarkerKind, size: f32, color: Color) -> iced::widget::Text<'a> {
    icon_text(kind.icon(), size).line_height(1.0).color(color)
}

/// `preview` with `marker`'s chip in its top right corner, or `preview`
/// alone.
fn marked_preview<'a, Message: 'a>(
    preview: Element<'a, Message>,
    marker: Option<&TileMarker>,
    dimmed: bool,
    tokens: Tokens,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let Some(marker) = marker else {
        return preview;
    };
    let ink = if dimmed {
        tokens.text_disabled
    } else {
        tokens.text_primary
    };
    // A circle: the glyph centred in a square of the ground's height.
    let chip = container(mark_glyph(marker.kind, tokens.mark_icon, ink))
        .center(Length::Fixed(tokens.mark_height));
    let chip = neutral_pill(chip, 0.0, theme);
    let chip = tooltip(chip, marker.label.clone(), TooltipPosition::Top, theme);
    let mark = container(chip)
        .padding(tokens.spacing_xs)
        .align_right(Length::Fill)
        .align_top(Length::Fill);
    stack![preview, mark].into()
}

/// A tile's preview over its caption row (name, then the check when
/// selected). The caption stays on one line, cut with "…".
fn content<'a, T, Message: 'a>(
    tile: &GridTile<T>,
    dimmed: bool,
    preview: &dyn Fn(&T, bool) -> Element<'a, Message>,
    tokens: Tokens,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color = if dimmed {
        tokens.text_disabled
    } else if tile.selected {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    // One line cut with "…", the whole name in a tooltip while cut, and
    // whole for `Operation::text` (screen readers, tests) either way.
    let name = crate::primitives::text_ellipsis(tile.label.clone(), theme)
        .font(tokens.font_small)
        .size(tokens.caption_size)
        .color(color)
        .tooltip_when_cut();
    // Line height 1.0: the glyph's box is then exactly `check_size`, the
    // empty slot's height, so a selected tile's caption row is no taller
    // than the others' (text's default 1.3 made it ~5px taller).
    let check: Element<'a, Message> = if tile.selected && !dimmed {
        icon_text(IconName::Check, tokens.check_size)
            .line_height(1.0)
            .color(tokens.accent)
            .into()
    } else {
        Space::new()
            .width(Length::Fixed(tokens.check_size))
            .height(Length::Fixed(tokens.check_size))
            .into()
    };
    let caption = row![name, check]
        .spacing(tokens.spacing_xs)
        .align_y(Alignment::Center);
    let preview = marked_preview(
        preview(&tile.item, dimmed),
        tile.marker.as_ref(),
        dimmed,
        tokens,
        theme,
    );
    column![preview, caption]
        .spacing(tokens.spacing_xs)
        .padding(tokens.spacing_sm)
        .width(Length::Fill)
        .into()
}

/// The tile's hairline, or a 2px accent ring when selected.
fn border(tokens: Tokens, selected: bool) -> Border {
    if selected {
        Border {
            color: tokens.accent,
            width: 2.0,
            radius: tokens.radius.into(),
        }
    } else {
        Border {
            color: tokens.border_color,
            width: tokens.border_width,
            radius: tokens.radius.into(),
        }
    }
}

/// An inert tile: a plain container, no button, no Tab stop.
fn still<'a, T, Message: 'a>(
    tile: &GridTile<T>,
    dimmed: bool,
    preview: &dyn Fn(&T, bool) -> Element<'a, Message>,
    tokens: Tokens,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let selected = tile.selected;
    container(content(tile, dimmed, preview, tokens, theme))
        .width(Length::Fill)
        .style(move |_: &iced::Theme| container::Style {
            background: Some(Background::Color(tokens.background)),
            border: border(tokens, selected),
            shadow: tokens.shadow,
            ..container::Style::default()
        })
        .into()
}

/// A selectable tile: hover and press fills (none on the selected one), a
/// focus ring, `Enter`/`Space` selecting like a click.
fn selectable<'a, T, Message: Clone + 'a>(
    tile: &GridTile<T>,
    preview: &dyn Fn(&T, bool) -> Element<'a, Message>,
    on_select: &dyn Fn(&T) -> Message,
    tokens: Tokens,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let selected = tile.selected;
    let message = on_select(&tile.item);
    let button = iced_button(content(tile, false, preview, tokens, theme))
        .padding(0)
        .width(Length::Fill)
        .style(move |_: &iced::Theme, status: iced_button::Status| {
            let background = match status {
                _ if selected => tokens.background,
                iced_button::Status::Hovered => tokens.hover,
                iced_button::Status::Pressed => tokens.pressed,
                _ => tokens.background,
            };
            iced_button::Style {
                background: Some(Background::Color(background)),
                text_color: tokens.text_primary,
                border: border(tokens, selected),
                shadow: tokens.shadow,
                snap: false,
            }
        })
        .on_press(message.clone());
    focusable(button, Some(message), tokens.radius, theme)
}

/// Lays `tiles` out in a [`reflow_grid`](fn@super::reflow_grid): rows of as
/// many columns as fit, the last row's tiles keeping the others' width.
fn layout<'a, T: 'a, Message: 'a>(
    tiles: Vec<GridTile<T>>,
    options: TileGridOptions,
    tokens: Tokens,
    render: impl Fn(&GridTile<T>) -> Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    super::reflow_grid::reflow_grid(
        tiles.iter().map(render).collect(),
        grid_options(options, tokens),
        theme,
    )
}

fn grid_options(options: TileGridOptions, tokens: Tokens) -> super::reflow_grid::ReflowGridOptions {
    super::reflow_grid::ReflowGridOptions {
        min_item_width: options.min_tile_width,
        max_columns: options.max_columns,
        spacing: Some(tokens.spacing_sm),
    }
}

/// The selectable grid — see this module's doc. `preview(item, dimmed)`
/// draws a tile's top part (`dimmed` is always `false` here);
/// `on_select(item)` is the message a tile sends.
pub fn tile_grid<'a, T: 'a, Message: Clone + 'a>(
    tiles: Vec<GridTile<T>>,
    options: TileGridOptions,
    preview: impl Fn(&T, bool) -> Element<'a, Message> + 'a,
    on_select: impl Fn(&T) -> Message + 'a,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let tokens = Tokens::capture(theme);
    layout(
        tiles,
        options,
        tokens,
        |tile| selectable(tile, &preview, &on_select, tokens, theme),
        theme,
    )
}

/// [`tile_grid`] that also reports where the arrow keys moved the focus,
/// with the tile's bounds, as `reflow_grid_with_focus` does: hand them to
/// `components::scroll_into_view` so a grid taller than its page never
/// takes the ring off screen.
pub fn tile_grid_with_focus<'a, T: 'a, Message: Clone + 'a>(
    tiles: Vec<GridTile<T>>,
    options: TileGridOptions,
    preview: impl Fn(&T, bool) -> Element<'a, Message> + 'a,
    on_select: impl Fn(&T) -> Message + 'a,
    on_focus_moved: impl Fn(iced::Rectangle) -> Message + 'a,
    theme: &'a HyprnuxTheme,
) -> Element<'a, Message> {
    let tokens = Tokens::capture(theme);
    super::reflow_grid::reflow_grid_with_focus(
        tiles
            .iter()
            .map(|tile| selectable(tile, &preview, &on_select, tokens, theme))
            .collect(),
        grid_options(options, tokens),
        on_focus_moved,
        theme,
    )
}

/// [`tile_grid`] dimmed and inert: `preview` gets `dimmed: true`, captions
/// are `text_disabled`, the selected tile keeps its ring but loses its
/// check, and no tile is a Tab stop.
pub fn tile_grid_disabled<'a, T: 'a, Message: 'a>(
    tiles: Vec<GridTile<T>>,
    options: TileGridOptions,
    preview: impl Fn(&T, bool) -> Element<'a, Message> + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let tokens = Tokens::capture(theme);
    layout(
        tiles,
        options,
        tokens,
        |tile| still(tile, true, &preview, tokens, theme),
        theme,
    )
}

/// [`tile_grid`]'s geometry, inert but not dimmed, for while the items
/// load: pass stand-in tiles (an empty well, an empty label) so the grid
/// already takes the room it will.
pub fn tile_grid_placeholder<'a, T: 'a, Message: 'a>(
    tiles: Vec<GridTile<T>>,
    options: TileGridOptions,
    preview: impl Fn(&T, bool) -> Element<'a, Message> + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let tokens = Tokens::capture(theme);
    layout(
        tiles,
        options,
        tokens,
        |tile| still(tile, false, &preview, tokens, theme),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::layout;
    use iced::advanced::widget::Tree;
    use iced::{Rectangle, Size};

    /// Five tiles laid out `width` wide: each tile's bounds, in order.
    fn tile_bounds(width: f32) -> Vec<Rectangle> {
        marked_tile_bounds(width, false)
    }

    /// [`tile_bounds`], with tiles 0 and 2 carrying a mark when `marked`.
    fn marked_tile_bounds(width: f32, marked: bool) -> Vec<Rectangle> {
        let theme = HyprnuxTheme::new(true);
        let tiles = (0..5)
            .map(|n| {
                let tile = GridTile::new(n, format!("{n}"), n == 1);
                if marked && n % 2 == 0 && n < 4 {
                    tile.with_marker(TileMarker::new(TileMarkerKind::Dynamic, "Dynamic"))
                } else {
                    tile
                }
            })
            .collect();
        let mut grid: Element<'_, ()> = tile_grid(
            tiles,
            TileGridOptions::default(),
            |_, _| Space::new().width(Length::Fill).height(60.0).into(),
            |_| (),
            &theme,
        );
        let mut tree = Tree::new(&grid);
        let renderer = crate::internal::test_support::renderer();
        let node = grid.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
        );
        node.children().iter().map(|tile| tile.bounds()).collect()
    }

    fn first_row(bounds: &[Rectangle]) -> usize {
        bounds.iter().filter(|tile| tile.y == bounds[0].y).count()
    }

    #[test]
    fn three_columns_fit_a_reading_width_page() {
        assert_eq!(first_row(&tile_bounds(900.0)), 3);
    }

    #[test]
    fn columns_drop_as_the_grid_narrows_and_never_reach_zero() {
        assert_eq!(first_row(&tile_bounds(400.0)), 2);
        assert_eq!(first_row(&tile_bounds(200.0)), 1);
        assert_eq!(first_row(&tile_bounds(1.0)), 1);
    }

    /// The tiles sit `spacing().sm` apart, the last row on the left at the
    /// others' width.
    #[test]
    fn tiles_keep_the_small_spacing_and_one_width() {
        let theme = HyprnuxTheme::new(true);
        let bounds = tile_bounds(900.0);
        let gap = theme.spacing().sm;
        assert_eq!(bounds[1].x - (bounds[0].x + bounds[0].width), gap);
        assert_eq!(bounds[3].x, bounds[0].x);
        assert!(bounds.iter().all(|tile| tile.width == bounds[0].width));
    }

    /// A mark never changes a tile's size: a marked tile lines up with the
    /// unmarked ones.
    #[test]
    fn a_marked_tile_keeps_the_size_of_the_others() {
        assert_eq!(marked_tile_bounds(900.0, true), tile_bounds(900.0));
    }

    /// Each sort of dynamic picture says itself with its own glyph; an
    /// unknown sort keeps the generic one.
    #[test]
    fn each_dynamic_sort_has_its_own_glyph() {
        use TileMarkerKind::*;
        assert_eq!(Dynamic.icon(), IconName::CircleHalfTilt);
        assert_eq!(DynamicAppearance.icon(), IconName::CircleHalfTilt);
        assert_eq!(DynamicTime.icon(), IconName::Clock);
        assert_eq!(DynamicSolar.icon(), IconName::SunHorizon);
        let glyphs =
            [DynamicAppearance, DynamicTime, DynamicSolar, Slideshow].map(TileMarkerKind::icon);
        for (i, a) in glyphs.iter().enumerate() {
            assert!(glyphs[i + 1..].iter().all(|b| b != a), "{a:?} drawn twice");
        }
    }

    /// What operations see of a grid: its texts, and whether a line was
    /// cut.
    #[derive(Default)]
    struct Seen(Vec<String>, bool);

    impl iced::advanced::widget::Operation for Seen {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            operate(self);
        }

        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        fn text(&mut self, _id: Option<&iced::widget::Id>, _bounds: Rectangle, text: &str) {
            self.0.push(text.to_string());
        }

        fn custom(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn std::any::Any,
        ) {
            if let Some(crate::internal::one_line::WasCut(cut)) = state.downcast_ref() {
                self.1 |= cut;
            }
        }
    }

    /// A name too long for its tile is cut with "…" (it never pushes the
    /// tile wider), and operations still see it whole.
    #[test]
    fn a_long_name_is_cut_and_stays_whole_for_operations() {
        crate::fonts::load_vendored_for_tests();
        const NAME: &str = "Northern lights over the fjord at the end of a long winter night";
        let theme = HyprnuxTheme::new(true);
        let seen_at = |width: f32| {
            let tiles = vec![GridTile::new(0, NAME, false)];
            let mut grid: Element<'_, ()> = tile_grid(
                tiles,
                TileGridOptions::default(),
                |_, _| Space::new().width(Length::Fill).height(60.0).into(),
                |_| (),
                &theme,
            );
            let mut tree = Tree::new(&grid);
            let renderer = crate::internal::test_support::renderer();
            let node = grid.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
            );
            let mut seen = Seen::default();
            grid.as_widget_mut().operate(
                &mut tree,
                iced::advanced::Layout::new(&node),
                &renderer,
                &mut seen,
            );
            (seen, node.children()[0].bounds().width)
        };
        let (narrow, tile_width) = seen_at(200.0);
        assert!(narrow.0.iter().any(|text| text == NAME), "{:?}", narrow.0);
        assert!(narrow.1, "cut in a 200 px grid");
        assert!(tile_width <= 200.0);
        let (wide, _) = seen_at(5000.0);
        assert!(!wide.1, "whole in a wide tile");
    }

    /// One tile named `name`, laid out in a grid `width` wide.
    fn one_tile<'a>(
        name: &str,
        width: f32,
        theme: &'a HyprnuxTheme,
    ) -> (Element<'a, ()>, Tree, layout::Node) {
        let tiles = vec![GridTile::new(0, name, false)];
        let mut grid: Element<'a, ()> = tile_grid(
            tiles,
            TileGridOptions::default(),
            |_, _| Space::new().width(Length::Fill).height(60.0).into(),
            |_| (),
            theme,
        );
        let mut tree = Tree::new(&grid);
        let node = grid.as_widget_mut().layout(
            &mut tree,
            &crate::internal::test_support::renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
        );
        (grid, tree, node)
    }

    const LONG_NAME: &str = "Northern lights over the fjord at the end of a long winter night";

    /// Cutting a name never changes its row: a tile with a long name is
    /// exactly as tall as one with a short name.
    #[test]
    fn a_cut_name_keeps_the_caption_row_height() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let height = |name: &str| {
            one_tile(name, 200.0, &theme).2.children()[0]
                .bounds()
                .height
        };
        let short = height("Dune");
        assert!(short > 60.0, "{short}");
        assert_eq!(height(LONG_NAME), short);
    }

    /// Hovering a tile's name shows the whole name in a tooltip only while
    /// it is cut.
    #[test]
    fn the_name_tooltip_shows_only_when_the_name_is_cut() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let tip_on_hover = |name: &str| {
            let (mut grid, mut tree, node) = one_tile(name, 200.0, &theme);
            let renderer = crate::internal::test_support::renderer();
            let tile = node.children()[0].bounds();
            // On the name: past the tile's padding, mid caption row.
            let pad = theme.spacing().sm;
            let on_name = iced::Point::new(
                tile.x + pad + 4.0,
                tile.y + tile.height - pad - theme.sizing().icon_small / 2.0,
            );
            let viewport = Rectangle::with_size(Size::new(200.0, 2000.0));
            let mut messages = Vec::new();
            grid.as_widget_mut().update(
                &mut tree,
                &iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: on_name }),
                iced::advanced::Layout::new(&node),
                iced::mouse::Cursor::Available(on_name),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut iced::advanced::Shell::new(&mut messages),
                &viewport,
            );
            let shown = grid
                .as_widget_mut()
                .overlay(
                    &mut tree,
                    iced::advanced::Layout::new(&node),
                    &renderer,
                    &viewport,
                    iced::Vector::ZERO,
                )
                .is_some();
            shown
        };
        assert!(tip_on_hover(LONG_NAME), "cut: the whole name on hover");
        assert!(!tip_on_hover("Dune"), "whole: no tooltip");
    }

    #[test]
    fn a_new_tile_has_no_mark_and_with_marker_sets_one() {
        let tile = GridTile::new((), "a", false);
        assert_eq!(tile.marker, None);
        let marker = TileMarker::new(TileMarkerKind::Slideshow, "Slideshow");
        assert_eq!(marker.kind, TileMarkerKind::Slideshow);
        assert_eq!(marker.label, "Slideshow");
        let tile = tile.with_marker(marker.clone());
        assert_eq!(tile.marker, Some(marker));
    }
}
