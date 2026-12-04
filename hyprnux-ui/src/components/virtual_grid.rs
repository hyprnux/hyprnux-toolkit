//! A grid (or list) that builds only the rows in view, for a few thousand
//! items: the rows above and below are empty space of their exact height,
//! so the scrollbar stays true.
//!
//! ```ignore
//! // state: scroll: VirtualScroll
//! components::virtual_grid(&apps, &state.scroll, options, |app, i| card(app, i), Message::Scrolled, &theme)
//!     .header(|| title())
//! // update: Message::Scrolled(viewport) => state.scroll.on_scroll(viewport),
//! //         a new search => return state.scroll.reset(),
//! ```
//!
//! The grid owns its scrollable. Its width and height are read at layout,
//! so the columns and the rows to build are right from the first frame;
//! the scroll offset comes from the app's [`VirtualScroll`], fed by
//! `on_scroll`. An optional header scrolls with the rows; its height is
//! measured at layout and used from the next frame on. It is given as a
//! function, like the items: the grid rebuilds what it shows on every
//! layout (a resize too), without a new `view`.
//!
//! Keyboard: nothing of its own. The focus already scrolls the focused
//! widget into view, and at least one row is built beyond each edge, so
//! Tab and Shift+Tab land on a built item, the view follows, and the next
//! frame builds the row after it.

use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::scrollable::{self, AbsoluteOffset, Viewport};
use iced::widget::{column, responsive, row, Space};
use iced::{Element, Event, Length, Rectangle, Size, Task, Vector};

use crate::components::reflow_grid::columns_for;
use crate::components::scrollbar::bar;
use crate::theme::HyprnuxTheme;

/// How a [`virtual_grid`] lays its items out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualGridOptions {
    /// The narrowest an item gets before a column is dropped.
    pub min_item_width: f32,
    /// The most columns, whatever the width.
    pub max_columns: usize,
    /// Between columns, between rows, and under the header.
    pub spacing: f32,
    /// Every row's height.
    pub row_height: f32,
    /// Rows built beyond each edge of the view; at least 1, so Tab always
    /// lands on a built item.
    pub overscan_rows: usize,
}

/// How a [`virtual_list`] lays its items out: one per row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualListOptions {
    /// Between rows, and under the header.
    pub spacing: f32,
    /// Every row's height.
    pub row_height: f32,
    /// Rows built beyond each edge of the view; at least 1.
    pub overscan_rows: usize,
}

impl From<VirtualListOptions> for VirtualGridOptions {
    fn from(list: VirtualListOptions) -> Self {
        Self {
            min_item_width: 0.0,
            max_columns: 1,
            spacing: list.spacing,
            row_height: list.row_height,
            overscan_rows: list.overscan_rows,
        }
    }
}

/// The scroll position of a [`virtual_grid`] or [`virtual_list`], kept by
/// the app: fed by its `on_scroll` message ([`Self::on_scroll`]), and able
/// to send it back to the top or to an item.
#[derive(Debug, Clone)]
pub struct VirtualScroll {
    id: iced::widget::Id,
    offset: f32,
    /// The view's width, as last laid out: the columns `scroll_to_index`
    /// counts, right from the first layout (`on_scroll` only comes with a
    /// scroll).
    width: Arc<AtomicU32>,
    /// The header's height plus the spacing under it, as last laid out.
    header: Arc<AtomicU32>,
    /// How many items the last layout built.
    built: Arc<AtomicUsize>,
}

impl Default for VirtualScroll {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualScroll {
    pub fn new() -> Self {
        Self {
            id: iced::widget::Id::unique(),
            offset: 0.0,
            width: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            header: Arc::new(AtomicU32::new(0.0f32.to_bits())),
            built: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Records where the view now is: call it from the `on_scroll` message.
    pub fn on_scroll(&mut self, viewport: Viewport) {
        self.offset = viewport.absolute_offset().y;
    }

    /// Back to the top (a new search, another filter).
    pub fn reset<Message: Send + 'static>(&mut self) -> Task<Message> {
        self.offset = 0.0;
        iced::widget::operation::scroll_to(self.id.clone(), AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    /// Brings item `index` to the top of the view (as far as the content
    /// allows), its row found from the width and the header's height of
    /// the last layout.
    pub fn scroll_to_index<Message: Send + 'static>(
        &mut self,
        index: usize,
        options: impl Into<VirtualGridOptions>,
    ) -> Task<Message> {
        let options = options.into();
        let columns = columns(f32::from_bits(self.width.load(Ordering::Relaxed)), &options);
        let y = self.header_extent() + (index / columns) as f32 * pitch(&options);
        self.offset = y;
        iced::widget::operation::scroll_to(self.id.clone(), AbsoluteOffset { x: 0.0, y })
    }

    /// How many items the last layout built: what the grid costs now.
    pub fn built(&self) -> usize {
        self.built.load(Ordering::Relaxed)
    }

    fn header_extent(&self) -> f32 {
        f32::from_bits(self.header.load(Ordering::Relaxed))
    }
}

/// A grid of `items` whose rows are built only while near the view.
/// `view(item, index)` builds one item, laid out at its column's width and
/// `row_height`. Add a header with [`VirtualGrid::header`].
pub fn virtual_grid<'a, T, Message: Clone + 'a>(
    items: &'a [T],
    scroll: &VirtualScroll,
    options: VirtualGridOptions,
    view: impl Fn(&'a T, usize) -> Element<'a, Message> + 'a,
    on_scroll: impl Fn(Viewport) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> VirtualGrid<'a, T, Message> {
    VirtualGrid {
        items,
        scroll: scroll.clone(),
        options,
        view: Rc::new(view),
        on_scroll: Rc::new(on_scroll),
        header: None,
        scrollbar: Rc::new(theme.scrollbar_style()),
    }
}

/// [`virtual_grid`] with one item per row.
pub fn virtual_list<'a, T, Message: Clone + 'a>(
    items: &'a [T],
    scroll: &VirtualScroll,
    options: VirtualListOptions,
    view: impl Fn(&'a T, usize) -> Element<'a, Message> + 'a,
    on_scroll: impl Fn(Viewport) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> VirtualGrid<'a, T, Message> {
    virtual_grid(items, scroll, options.into(), view, on_scroll, theme)
}

type ScrollbarStyle = Rc<dyn Fn(&iced::Theme, scrollable::Status) -> scrollable::Style>;

/// A [`virtual_grid`] or [`virtual_list`] being built; an `Element` once
/// converted.
pub struct VirtualGrid<'a, T, Message> {
    items: &'a [T],
    scroll: VirtualScroll,
    options: VirtualGridOptions,
    view: Rc<dyn Fn(&'a T, usize) -> Element<'a, Message> + 'a>,
    on_scroll: Rc<dyn Fn(Viewport) -> Message + 'a>,
    header: Option<Rc<dyn Fn() -> Element<'a, Message> + 'a>>,
    scrollbar: ScrollbarStyle,
}

impl<'a, T, Message: Clone + 'a> VirtualGrid<'a, T, Message> {
    /// Content above the rows that scrolls with them (a title, a count,
    /// filters), at its own height: `header()` builds it, on every layout.
    pub fn header(mut self, header: impl Fn() -> Element<'a, Message> + 'a) -> Self {
        self.header = Some(Rc::new(header));
        self
    }
}

impl<'a, T, Message: Clone + 'a> From<VirtualGrid<'a, T, Message>> for Element<'a, Message> {
    fn from(grid: VirtualGrid<'a, T, Message>) -> Self {
        let VirtualGrid {
            items,
            scroll,
            options,
            view,
            on_scroll,
            header,
            scrollbar,
        } = grid;
        let options = VirtualGridOptions {
            overscan_rows: options.overscan_rows.max(1),
            ..options
        };
        if header.is_none() {
            scroll.header.store(0.0f32.to_bits(), Ordering::Relaxed);
        }
        responsive(move |size| {
            scroll.width.store(size.width.to_bits(), Ordering::Relaxed);
            let window = window(
                items.len(),
                size.width,
                size.height,
                scroll.offset,
                scroll.header_extent(),
                &options,
            );
            scroll
                .built
                .store(window.built(items.len()), Ordering::Relaxed);
            let mut content = iced::widget::Column::new();
            if let Some(header) = &header {
                content = content.push(Element::new(Measure {
                    content: column![header(), Space::new().height(options.spacing)].into(),
                    extent: scroll.header.clone(),
                }));
            }
            content = content.push(rows(items, &window, &options, view.as_ref()));
            let on_scroll = on_scroll.clone();
            let style = scrollbar.clone();
            scrollable::Scrollable::new(content)
                .id(scroll.id.clone())
                .direction(scrollable::Direction::Vertical(bar()))
                .style(move |theme, status| style(theme, status))
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |viewport| on_scroll(viewport))
                .into()
        })
        .into()
    }
}

/// Which rows a frame builds, and the empty space around them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Window {
    columns: usize,
    rows: usize,
    /// The first row built.
    first: usize,
    /// One past the last row built.
    last: usize,
}

impl Window {
    fn built(&self, count: usize) -> usize {
        (self.last * self.columns).min(count) - (self.first * self.columns).min(count)
    }
}

fn columns(width: f32, options: &VirtualGridOptions) -> usize {
    if options.max_columns <= 1 {
        1
    } else {
        columns_for(
            width,
            options.min_item_width,
            options.max_columns,
            options.spacing,
        )
    }
}

fn pitch(options: &VirtualGridOptions) -> f32 {
    options.row_height + options.spacing
}

/// The rows of `count` items to build for a view `height` tall at `offset`,
/// below a header `header` tall (spacing included), `overscan_rows` beyond
/// each edge.
fn window(
    count: usize,
    width: f32,
    height: f32,
    offset: f32,
    header: f32,
    options: &VirtualGridOptions,
) -> Window {
    let columns = columns(width, options);
    let rows = count.div_ceil(columns);
    let pitch = pitch(options).max(1.0);
    let top = (offset - header).max(0.0);
    let bottom = (offset + height - header).max(0.0);
    let first = ((top / pitch).floor() as usize).saturating_sub(options.overscan_rows);
    let last = ((bottom / pitch).ceil() as usize + options.overscan_rows).min(rows);
    Window {
        columns,
        rows,
        first: first.min(last),
        last,
    }
}

/// The built rows between their spacers: every row `row_height` tall and
/// `spacing` apart, so the column is as tall as all rows would be.
fn rows<'a, T, Message: 'a>(
    items: &'a [T],
    window: &Window,
    options: &VirtualGridOptions,
    view: &dyn Fn(&'a T, usize) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let pitch = pitch(options);
    let mut block = iced::widget::Column::new().width(Length::Fill);
    if window.first > 0 {
        block = block.push(Space::new().height(window.first as f32 * pitch));
    }
    for r in window.first..window.last {
        let start = r * window.columns;
        let mut cells = row![].spacing(options.spacing).height(options.row_height);
        for i in start..start + window.columns {
            cells = match items.get(i) {
                Some(item) => cells.push(
                    iced::widget::container(view(item, i))
                        .width(Length::FillPortion(1))
                        .height(Length::Fill),
                ),
                // The last row keeps the others' column widths.
                None => cells.push(Space::new().width(Length::FillPortion(1))),
            };
        }
        block = block.push(cells);
        if r + 1 < window.rows {
            block = block.push(Space::new().height(options.spacing));
        }
    }
    if window.last < window.rows {
        let below = (window.rows - window.last) as f32 * pitch - options.spacing;
        block = block.push(Space::new().height(below));
    }
    block.into()
}

/// `content`, recording the height it is laid out at.
struct Measure<'a, Message> {
    content: Element<'a, Message>,
    extent: Arc<AtomicU32>,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Measure<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let content = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = content.size();
        self.extent.store(size.height.to_bits(), Ordering::Relaxed);
        layout::Node::with_children(size, vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                content,
                renderer,
                operation,
            );
        }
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                content,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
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
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                content,
                cursor,
                viewport,
            );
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
        layout
            .children()
            .next()
            .map(|content| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    content,
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        let content = layout.children().next()?;
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            content,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(columns: usize) -> VirtualGridOptions {
        VirtualGridOptions {
            min_item_width: 100.0,
            max_columns: columns,
            spacing: 10.0,
            row_height: 90.0,
            overscan_rows: 1,
        }
    }

    /// At the top, the rows in view plus one more are built, whatever the
    /// item count; the columns follow the width.
    #[test]
    fn only_the_rows_in_view_and_one_more_are_built() {
        // 5000 items, 4 columns (430 px fit 4 × 100 + 3 × 10), a 300 px
        // view: rows of 100 px pitch, 3 in view, 1 overscan below.
        let w = window(5000, 430.0, 300.0, 0.0, 0.0, &options(6));
        assert_eq!(w.columns, 4);
        assert_eq!(w.rows, 1250);
        assert_eq!((w.first, w.last), (0, 4));
        assert_eq!(w.built(5000), 16);
    }

    /// Scrolled into the middle, the window moves with one row of margin on
    /// each side; the header pushes the rows down by its height.
    #[test]
    fn the_window_follows_the_offset_and_the_header() {
        let w = window(5000, 430.0, 300.0, 1000.0, 0.0, &options(6));
        assert_eq!((w.first, w.last), (9, 14));
        let with_header = window(5000, 430.0, 300.0, 1000.0, 200.0, &options(6));
        assert_eq!((with_header.first, with_header.last), (7, 12));
    }

    /// The end of the list builds the last rows only, the last row partly
    /// filled; a list has one column.
    #[test]
    fn the_end_and_a_list() {
        let w = window(10, 430.0, 300.0, 10_000.0, 0.0, &options(6));
        assert_eq!((w.first, w.last, w.rows), (3, 3, 3));
        assert_eq!(w.built(10), 0);
        let near_end = window(10, 430.0, 300.0, 50.0, 0.0, &options(6));
        assert_eq!(near_end.built(10), 10);
        let list = window(
            10,
            430.0,
            300.0,
            0.0,
            0.0,
            &VirtualListOptions {
                spacing: 10.0,
                row_height: 90.0,
                overscan_rows: 1,
            }
            .into(),
        );
        assert_eq!((list.columns, list.last), (1, 4));
    }

    /// Laid out, the grid builds a window's worth of items however many
    /// there are, and its header is measured.
    #[test]
    fn a_laid_out_grid_builds_a_window_and_measures_its_header() {
        use crate::internal::test_support::Harness;
        let items: &'static [u32] = Vec::leak((0..5000).collect());
        let theme = HyprnuxTheme::new(true);
        let scroll = VirtualScroll::new();
        let grid: Element<'static, ()> = virtual_grid(
            items,
            &scroll,
            options(6),
            |n: &u32, _| {
                iced::widget::text(n.to_string())
                    .font(iced::Font::DEFAULT)
                    .into()
            },
            |_| (),
            &theme,
        )
        .header(|| Space::new().height(40.0).into())
        .into();
        let _harness = Harness::new(grid);
        assert!(
            scroll.built() > 0 && scroll.built() < 100,
            "{}",
            scroll.built()
        );
        assert_eq!(scroll.header_extent(), 50.0);
    }

    /// The measure behind this widget: building and laying out 200, 1000
    /// and 5000 cards, every one with `reflow_grid`, a window of them here.
    /// Run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_against_a_full_grid() {
        use crate::components::reflow_grid::{reflow_grid, ReflowGridOptions};
        use crate::internal::test_support::Harness;
        use std::time::Instant;
        let theme = HyprnuxTheme::new(true);
        fn card(n: &u32) -> Element<'static, ()> {
            iced::widget::container(iced::widget::text(n.to_string()).font(iced::Font::DEFAULT))
                .padding(8)
                .height(90.0)
                .into()
        }
        for count in [200usize, 1000, 5000] {
            let items: &'static [u32] = Vec::leak((0..count as u32).collect());
            let start = Instant::now();
            let full: Element<'static, ()> = reflow_grid(
                items.iter().map(card).collect(),
                ReflowGridOptions {
                    min_item_width: 100.0,
                    max_columns: 6,
                    ..Default::default()
                },
                &theme,
            );
            let _ = Harness::new(full);
            let full_time = start.elapsed();
            let scroll = VirtualScroll::new();
            let start = Instant::now();
            let grid: Element<'static, ()> =
                virtual_grid(items, &scroll, options(6), |n, _| card(n), |_| (), &theme).into();
            let _ = Harness::new(grid);
            let virtual_time = start.elapsed();
            println!(
                "{count} cards: full grid {full_time:?} ({count} built), virtual {virtual_time:?} ({} built)",
                scroll.built()
            );
        }
    }

    /// Right after a first layout, before any scroll, `scroll_to_index`
    /// counts the grid's real columns: item 30 of a 5-column grid is on
    /// row 6, not row 30.
    #[test]
    fn scroll_to_index_counts_the_laid_out_columns_before_any_scroll() {
        use crate::internal::test_support::Harness;
        let items: &'static [u32] = Vec::leak((0..5000).collect());
        let theme = HyprnuxTheme::new(true);
        let mut scroll = VirtualScroll::new();
        let grid: Element<'static, ()> = virtual_grid(
            items,
            &scroll,
            options(6),
            |n: &u32, _| {
                iced::widget::text(n.to_string())
                    .font(iced::Font::DEFAULT)
                    .into()
            },
            |_| (),
            &theme,
        )
        .into();
        // The harness lays out 600 px wide: 5 columns of at least 100 px.
        let _harness = Harness::new(grid);
        let _: Task<()> = scroll.scroll_to_index(30, options(6));
        assert_eq!(scroll.offset, 6.0 * pitch(&options(6)));
    }
}
