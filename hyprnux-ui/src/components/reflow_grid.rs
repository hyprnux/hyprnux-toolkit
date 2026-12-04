//! A plain grid of any elements that fits as many columns as its width
//! allows: the part of `tile_grid` that app cards need, without
//! its selection frame or button (an `app_card` cannot sit inside a
//! button). The columns are counted on every layout pass, so a resize
//! reflows it with no new `view`; the last row stays left-aligned and its
//! items keep the others' width.
//!
//! The grid adds no Tab stop of its own; its items keep theirs. While the
//! focus is in an item, the arrow keys move it to the item beside, above or
//! below, onto that item's first Tab stop with its ring, when the item did
//! not use the key itself.
//!
//! Items are laid out at their column's width and their own height (a row
//! is as tall as its tallest item): give them a `Shrink` or fixed height,
//! not `Fill`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::{self, key};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::components::focus::{FocusFirst, FocusProbe, ScrollToShow, Scrollables, UnfocusAll};
use crate::theme::HyprnuxTheme;

/// How [`reflow_grid`] reflows, built with `..Default::default()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflowGridOptions {
    /// The narrowest an item gets before a column is dropped.
    pub min_item_width: f32,
    /// The most columns, whatever the width.
    pub max_columns: usize,
    /// Between columns and between rows; `None` is `spacing().sm`.
    pub spacing: Option<f32>,
}

impl Default for ReflowGridOptions {
    fn default() -> Self {
        Self {
            min_item_width: 200.0,
            max_columns: 6,
            spacing: None,
        }
    }
}

/// The grid of `items`. See the module doc.
pub fn reflow_grid<'a, Message: 'a>(
    items: Vec<Element<'a, Message>>,
    options: ReflowGridOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(ReflowGrid {
        items,
        min_item_width: options.min_item_width,
        max_columns: options.max_columns,
        spacing: options.spacing.unwrap_or(theme.spacing().sm),
        on_focus_moved: None,
    })
}

/// [`reflow_grid`] that also reports where an arrow key moved the focus:
/// `on_focus_moved` gets the bounds of the item now focused, which the app
/// hands to [`scroll_into_view`] with its scrollable's id. Without it a
/// grid taller than its scrollable can move the focus off screen.
///
/// ```ignore
/// Message::FocusMoved(bounds) => components::scroll_into_view(page_scroll_id(), bounds, &theme),
/// ```
pub fn reflow_grid_with_focus<'a, Message: 'a>(
    items: Vec<Element<'a, Message>>,
    options: ReflowGridOptions,
    on_focus_moved: impl Fn(Rectangle) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(ReflowGrid {
        items,
        min_item_width: options.min_item_width,
        max_columns: options.max_columns,
        spacing: options.spacing.unwrap_or(theme.spacing().sm),
        on_focus_moved: Some(Box::new(on_focus_moved)),
    })
}

/// The task that scrolls the scrollable `scrollable` just enough to show
/// `target` (an item's bounds, as [`reflow_grid_with_focus`] reports them)
/// with `spacing().sm` around it, and does nothing when it already shows.
pub fn scroll_into_view<Message: Send + 'static>(
    scrollable: impl Into<iced::widget::Id>,
    target: Rectangle,
    theme: &HyprnuxTheme,
) -> iced::Task<Message> {
    iced::advanced::widget::operate(ScrollToShow {
        scrollables: Scrollables::Named(scrollable.into()),
        target,
        margin: theme.spacing().sm,
    })
}

/// How many columns [`reflow_grid`] lays out in `width` with `options`:
/// what a caller needs to work out how many rows of its items fit a
/// window before laying them out (with the items' own fixed height).
pub fn reflow_grid_columns(width: f32, options: ReflowGridOptions, theme: &HyprnuxTheme) -> usize {
    columns_for(
        width,
        options.min_item_width,
        options.max_columns,
        options.spacing.unwrap_or(theme.spacing().sm),
    )
}

/// How many columns of at least `min_width` fit `width` with `spacing`
/// between them, between 1 and `max_columns`. Shared with `tile_grid`.
pub(crate) fn columns_for(width: f32, min_width: f32, max_columns: usize, spacing: f32) -> usize {
    let mut columns = max_columns.max(1);
    while columns > 1 && min_width * columns as f32 + spacing * (columns - 1) as f32 > width {
        columns -= 1;
    }
    columns
}

/// Where an arrow key takes the focus from item `from` in a grid of
/// `count` items in `columns` columns, or `None` at an edge. Shared with
/// `shelf_keys`, a grid of one row.
pub(crate) fn step(
    from: usize,
    count: usize,
    columns: usize,
    key: &keyboard::Key,
) -> Option<usize> {
    let columns = columns.max(1);
    let to = match key {
        keyboard::Key::Named(key::Named::ArrowRight) => from.checked_add(1)?,
        keyboard::Key::Named(key::Named::ArrowLeft) => from.checked_sub(1)?,
        keyboard::Key::Named(key::Named::ArrowDown) => from.checked_add(columns)?,
        keyboard::Key::Named(key::Named::ArrowUp) => from.checked_sub(columns)?,
        _ => return None,
    };
    (to < count).then_some(to)
}

struct ReflowGrid<'a, Message> {
    items: Vec<Element<'a, Message>>,
    min_item_width: f32,
    max_columns: usize,
    spacing: f32,
    on_focus_moved: Option<Box<dyn Fn(Rectangle) -> Message + 'a>>,
}

/// The columns of the last layout pass, for the arrows.
#[derive(Default)]
struct State {
    columns: usize,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ReflowGrid<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.width(Length::Fill).height(Length::Shrink);
        // Unbounded (a horizontal scrollable, a `Shrink` parent): as wide as
        // its widest row of narrowest items, never infinite columns.
        let width = match limits.max().width {
            width if width.is_finite() => width,
            _ => {
                let columns = self.max_columns.max(1).min(self.items.len().max(1));
                self.min_item_width * columns as f32 + self.spacing * (columns - 1) as f32
            }
        };
        let columns = columns_for(width, self.min_item_width, self.max_columns, self.spacing);
        tree.state.downcast_mut::<State>().columns = columns;
        let column_width =
            ((width - self.spacing * (columns - 1) as f32) / columns as f32).max(0.0);
        let item_limits = layout::Limits::new(
            Size::new(column_width, 0.0),
            Size::new(column_width, f32::INFINITY),
        );

        let mut nodes = Vec::with_capacity(self.items.len());
        let mut top = 0.0;
        for (row, (items, trees)) in self
            .items
            .chunks_mut(columns)
            .zip(tree.children.chunks_mut(columns))
            .enumerate()
        {
            if row > 0 {
                top += self.spacing;
            }
            let mut height: f32 = 0.0;
            for (column, (item, tree)) in items.iter_mut().zip(trees).enumerate() {
                let left = column as f32 * (column_width + self.spacing);
                let node = item
                    .as_widget_mut()
                    .layout(tree, renderer, &item_limits)
                    .move_to(Point::new(left, top));
                height = height.max(node.size().height);
                nodes.push(node);
            }
            top += height;
        }
        layout::Node::with_children(Size::new(width, top.max(limits.min().height)), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((item, tree), layout) in self
                .items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                item.as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((item, tree), layout) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            item.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        if shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
            return;
        };
        if !modifiers.is_empty() {
            return;
        }
        let layouts: Vec<Layout<'_>> = layout.children().collect();
        let focused = self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(&layouts)
            .position(|((item, tree), layout)| {
                let mut probe = FocusProbe::default();
                item.as_widget_mut()
                    .operate(tree, *layout, renderer, &mut probe);
                probe.focused
            });
        let Some(from) = focused else {
            return;
        };
        let columns = tree.state.downcast_ref::<State>().columns;
        let Some(to) = step(from, self.items.len(), columns, key) else {
            return;
        };
        self.items[from].as_widget_mut().operate(
            &mut tree.children[from],
            layouts[from],
            renderer,
            &mut UnfocusAll,
        );
        self.items[to].as_widget_mut().operate(
            &mut tree.children[to],
            layouts[to],
            renderer,
            &mut FocusFirst::default(),
        );
        if let Some(on_focus_moved) = &self.on_focus_moved {
            shell.publish(on_focus_moved(layouts[to].bounds()));
        }
        shell.capture_event();
        shell.request_redraw();
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((item, tree), layout) in self
            .items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .filter(|(_, layout)| layout.bounds().intersects(viewport))
        {
            item.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((item, tree), layout)| {
                item.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.items,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::focus::{offset_to_show, Span};
    use iced::widget::Space;

    #[test]
    fn the_scroll_moves_only_as_far_as_needed() {
        let shown = Span {
            from: 100.0,
            length: 300.0,
        };
        assert_eq!(
            offset_to_show(150.0, 50.0, shown, 8.0),
            None,
            "already on screen"
        );
        assert_eq!(
            offset_to_show(380.0, 60.0, shown, 8.0),
            Some(148.0),
            "below: its bottom shows"
        );
        assert_eq!(
            offset_to_show(40.0, 60.0, shown, 8.0),
            Some(32.0),
            "above: its top shows"
        );
        assert_eq!(
            offset_to_show(4.0, 60.0, shown, 8.0),
            Some(0.0),
            "never before the start"
        );
    }

    /// Notes the scrollable's offset as an operation sees it.
    #[derive(Default)]
    struct Offset(Option<f32>);

    impl Operation for Offset {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn iced::advanced::widget::operation::Scrollable,
        ) {
            self.0 = Some(translation.y);
        }
    }

    /// `scroll_into_view`'s operation on a real scrollable, as iced reports its bounds:
    /// a 300 px view over 600 px of space, a 100 px item, then room after
    /// it (the scrollable clamps an offset past its content's end).
    #[test]
    fn scroll_into_view_moves_a_real_scrollable_just_enough() {
        let renderer = crate::internal::test_support::renderer();
        let mut element: Element<'_, ()> = iced::widget::scrollable(iced::widget::column![
            Space::new().width(Length::Fill).height(600.0),
            Space::new().width(Length::Fill).height(100.0),
            Space::new().width(Length::Fill).height(200.0),
        ])
        .id(iced::widget::Id::new("s"))
        .height(300.0)
        .into();
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(400.0, 1000.0)),
        );
        let root = Layout::new(&node);
        let content = root.children().next().expect("the content");
        let item = content.children().nth(1).expect("the item").bounds();
        let top_item = content.children().next().expect("the space").bounds();
        let mut run = |target: Rectangle| {
            element.as_widget_mut().operate(
                &mut tree,
                root,
                &renderer,
                &mut ScrollToShow {
                    scrollables: Scrollables::Named(iced::widget::Id::new("s")),
                    target,
                    margin: 8.0,
                },
            );
            let mut offset = Offset::default();
            element
                .as_widget_mut()
                .operate(&mut tree, root, &renderer, &mut offset);
            offset.0.expect("the scrollable reports its offset")
        };
        // Below the view: scrolled until its bottom and the margin show.
        assert_eq!(run(item), 600.0 + 100.0 + 8.0 - 300.0);
        // The item now shows: nothing moves.
        assert_eq!(run(item), 408.0);
        // Back up to the top of the first space.
        let top = Rectangle {
            height: 50.0,
            ..top_item
        };
        assert_eq!(run(top), 0.0);
    }

    #[test]
    fn columns_fit_the_width_between_one_and_the_maximum() {
        assert_eq!(columns_for(900.0, 200.0, 6, 12.0), 4);
        assert_eq!(columns_for(424.0, 200.0, 6, 12.0), 2);
        assert_eq!(columns_for(100.0, 200.0, 6, 12.0), 1);
        assert_eq!(columns_for(5000.0, 200.0, 6, 12.0), 6);
        assert_eq!(columns_for(5000.0, 200.0, 0, 12.0), 1);
    }

    #[test]
    fn the_arrows_move_by_item_and_by_row_and_stop_at_the_edges() {
        use key::Named::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
        let arrow = |named| keyboard::Key::Named(named);
        // 7 items in 3 columns: rows 0 1 2 / 3 4 5 / 6.
        assert_eq!(step(0, 7, 3, &arrow(ArrowRight)), Some(1));
        assert_eq!(step(0, 7, 3, &arrow(ArrowLeft)), None);
        assert_eq!(step(1, 7, 3, &arrow(ArrowDown)), Some(4));
        assert_eq!(step(4, 7, 3, &arrow(ArrowDown)), None, "no item under");
        assert_eq!(step(6, 7, 3, &arrow(ArrowUp)), Some(3));
        assert_eq!(step(6, 7, 3, &arrow(ArrowRight)), None);
        assert_eq!(
            step(2, 7, 3, &arrow(ArrowRight)),
            Some(3),
            "wraps to the next row"
        );
        assert_eq!(
            step(0, 7, 3, &keyboard::Key::Named(key::Named::Enter)),
            None
        );
    }

    /// Six focusable buttons in a 3-column grid, each sending its index.
    fn simulated() -> iced_test::Simulator<'static, usize> {
        let theme = HyprnuxTheme::new(true);
        let items = (0..6)
            .map(|n| {
                let button =
                    iced::widget::button(Space::new().width(Length::Fill).height(30.0)).on_press(n);
                crate::components::focus::Focusable::new(button, 4.0, &theme)
                    .on_activate(n)
                    .id(iced::widget::Id::from(format!("item-{n}")))
                    .into()
            })
            .collect();
        let options = ReflowGridOptions {
            min_item_width: 100.0,
            max_columns: 3,
            spacing: Some(8.0),
        };
        iced_test::simulator(reflow_grid(items, options, &theme))
    }

    #[test]
    fn an_unbounded_grid_stays_finite() {
        let theme = HyprnuxTheme::new(true);
        let items: Vec<Element<'_, ()>> = (0..5)
            .map(|_| Space::new().width(Length::Fill).height(10.0).into())
            .collect();
        let options = ReflowGridOptions {
            min_item_width: 100.0,
            max_columns: 3,
            spacing: Some(10.0),
        };
        let mut grid = reflow_grid(items, options, &theme);
        let mut tree = Tree::new(&grid);
        let renderer = crate::internal::test_support::renderer();
        let node = grid.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::INFINITE),
        );
        assert_eq!(node.size().width, 320.0);
    }

    /// The app learns where the focus went, to scroll it into view.
    #[test]
    fn a_moved_focus_reports_the_item_bounds() {
        let theme = HyprnuxTheme::new(true);
        let items = (0..6)
            .map(|n| {
                let button = iced::widget::button(Space::new().width(Length::Fill).height(30.0))
                    .padding(0)
                    .on_press(None);
                crate::components::focus::Focusable::new(button, 4.0, &theme)
                    .on_activate(None)
                    .id(iced::widget::Id::from(format!("item-{n}")))
                    .into()
            })
            .collect();
        let options = ReflowGridOptions {
            min_item_width: 100.0,
            max_columns: 3,
            spacing: Some(8.0),
        };
        let grid = reflow_grid_with_focus(items, options, Some, &theme);
        let mut ui = iced_test::simulator(grid);
        ui.click(iced::widget::Id::new("item-0"))
            .expect("on screen");
        ui.tap_key(key::Named::ArrowDown);
        let moved: Vec<Rectangle> = ui.into_messages().flatten().collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].y, 30.0 + 8.0, "the second row");
    }

    #[test]
    fn the_arrows_move_the_focus_between_items() {
        use key::Named::{ArrowDown, ArrowLeft, Enter};
        let mut ui = simulated();
        ui.click(iced::widget::Id::new("item-1"))
            .expect("on screen");
        ui.tap_key(ArrowDown);
        ui.tap_key(Enter);
        ui.tap_key(ArrowLeft);
        ui.tap_key(Enter);
        // The click sends 1; Down lands on 4, Left on 3.
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [1, 4, 3]);
    }

    /// The last row keeps the others' width and stays left-aligned; rows
    /// stack at their tallest item.
    #[test]
    fn the_items_take_the_column_width() {
        let theme = HyprnuxTheme::new(true);
        let items: Vec<Element<'_, ()>> = (0..5)
            .map(|n| {
                Space::new()
                    .width(Length::Fill)
                    .height(40.0 + n as f32)
                    .into()
            })
            .collect();
        let options = ReflowGridOptions {
            min_item_width: 100.0,
            max_columns: 3,
            spacing: Some(10.0),
        };
        let mut grid = reflow_grid(items, options, &theme);
        let mut tree = Tree::new(&grid);
        let renderer = crate::internal::test_support::renderer();
        let node = grid.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(320.0, 1000.0)),
        );
        let bounds: Vec<Rectangle> = node.children().iter().map(|child| child.bounds()).collect();
        assert_eq!(bounds.len(), 5);
        assert!(bounds.iter().all(|b| b.width == 100.0));
        assert_eq!(bounds[1].x, 110.0);
        assert_eq!(bounds[3].x, 0.0, "the last row starts at the left");
        assert_eq!(bounds[3].y, 42.0 + 10.0, "under the first row's tallest");
        assert_eq!(node.size().height, 52.0 + 44.0);
    }
}
