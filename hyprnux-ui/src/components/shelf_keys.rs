//! A band of Tab stops, a shelf of cards, that the Left and Right arrows
//! walk too: Right goes where Tab would and Left where Shift+Tab
//! would, never out of the band nor round from one end to the other, and
//! the band's scrollable follows the focus.
//!
//! ```ignore
//! components::shelf_keys(
//!     components::themed_scrollable_horizontal(row(cards).spacing(theme.spacing().sm), &theme),
//!     &theme,
//! )
//! ```
//!
//! Wrap the scrollable, not its content: only the scrollables inside follow
//! the focus. Every item keeps its own Tab stops. An arrow an item uses
//! itself (a text field's caret) stays its own, and with a modifier held or
//! the focus outside the band, the arrows do nothing here.
//!
//! [`rail_keys`] is the same band standing up, for a rail's entries
//! (`sidebar_rail_with` with `SidebarRailOptions::keys`): Down and Up walk
//! it, Home and End go to its ends.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard;
use iced::{Element, Event, Length, Rectangle, Size, Vector};

use crate::components::focus::{scroll_to_focus, FindFocusSlot, FocusIndex};
use crate::components::reflow_grid::step;
use crate::theme::HyprnuxTheme;

/// Which way a band of Tab stops runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// A shelf: Left and Right.
    Row,
    /// A rail: Up and Down, Home and End.
    Column,
}

/// `content` with Left and Right moving the focus along it, see the
/// module's doc. The focused item shows with `theme.spacing().sm` around
/// it, like Tab shows it.
pub fn shelf_keys<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(ShelfKeys {
        content: content.into(),
        margin: theme.spacing().sm,
        axis: Axis::Row,
    })
}

/// `content` with Down and Up moving the focus along it, Home and End to
/// its first and last stop, never out of it nor round it; the scrollables
/// inside follow the focus. A rail's entries: wrap the rail's scrollable.
pub(crate) fn rail_keys<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(ShelfKeys {
        content: content.into(),
        margin: theme.spacing().sm,
        axis: Axis::Column,
    })
}

/// Where `key` takes the focus from stop `from` of `count` along `axis`,
/// or `None` (another key, or past an end).
fn band_step(axis: Axis, from: usize, count: usize, key: &keyboard::Key) -> Option<usize> {
    use keyboard::key::Named;
    match axis {
        // A grid of one row: Left and Right only.
        Axis::Row => step(from, count, count, key),
        Axis::Column => {
            let to = match key {
                keyboard::Key::Named(Named::ArrowDown) => from.checked_add(1)?,
                keyboard::Key::Named(Named::ArrowUp) => from.checked_sub(1)?,
                keyboard::Key::Named(Named::Home) => 0,
                keyboard::Key::Named(Named::End) => count.checked_sub(1)?,
                _ => return None,
            };
            (to < count).then_some(to)
        }
    }
}

struct ShelfKeys<'a, Message> {
    content: Element<'a, Message>,
    margin: f32,
    axis: Axis,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ShelfKeys<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
            return;
        };
        if !modifiers.is_empty() {
            return;
        }
        let mut slot = FindFocusSlot::default();
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut slot);
        let Some(to) = slot
            .found
            .as_ref()
            .and_then(|found| band_step(self.axis, found.index, slot.count, key))
        else {
            return;
        };
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut FocusIndex::new(to));
        scroll_to_focus(&mut self.content, tree, layout, renderer, self.margin);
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::focus::focusable;
    use crate::internal::test_support::{key, Harness};
    use iced::keyboard::key::Named;
    use iced::widget::{row, scrollable, text_input, Space};

    /// `items` stops 100 px wide in a horizontal scrollable, 600 px of it
    /// on screen.
    fn shelf(items: usize, theme: &HyprnuxTheme) -> Element<'static, usize> {
        let cards = (0..items)
            .map(|i| focusable(Space::new().width(100.0).height(40.0), Some(i), 4.0, theme));
        shelf_keys(
            scrollable(iced::widget::Row::with_children(cards)).direction(
                scrollable::Direction::Horizontal(scrollable::Scrollbar::new()),
            ),
            theme,
        )
    }

    fn focused(harness: &mut Harness<usize>) -> Option<usize> {
        let mut slot = FindFocusSlot::default();
        harness.operate(&mut slot);
        slot.found.map(|found| found.index)
    }

    /// Right and Left step along the band, stop at its ends, and leave a
    /// focus outside it where it is.
    #[test]
    fn the_arrows_walk_the_band_and_stop_at_its_ends() {
        let theme = HyprnuxTheme::new(true);
        let mut band = Harness::new(shelf(3, &theme));
        band.operate(&mut FocusIndex::new(0));
        band.press(key(Named::ArrowRight));
        assert_eq!(focused(&mut band), Some(1));
        band.press(key(Named::ArrowRight));
        band.press(key(Named::ArrowRight));
        assert_eq!(focused(&mut band), Some(2), "no wrap past the last");
        band.press(key(Named::ArrowLeft));
        band.press(key(Named::ArrowLeft));
        band.press(key(Named::ArrowLeft));
        assert_eq!(focused(&mut band), Some(0), "no wrap before the first");

        let outside = focusable(Space::new().width(50.0).height(40.0), Some(9), 4.0, &theme);
        let mut page = Harness::new(row![outside, shelf(3, &theme)].into());
        page.operate(&mut FocusIndex::new(0));
        page.press(key(Named::ArrowRight));
        assert_eq!(focused(&mut page), Some(0), "the focus is not the band's");
    }

    /// A text field in the band keeps its caret keys.
    #[test]
    fn an_item_that_uses_the_arrow_keeps_it() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let field = text_input("Search", "abc")
            .on_input(|_| 0usize)
            .width(200.0);
        let card = focusable(Space::new().width(100.0).height(40.0), Some(1), 4.0, &theme);
        let mut band = Harness::new(shelf_keys(row![field, card], &theme));
        band.operate(&mut FocusIndex::new(0));
        band.press(key(Named::ArrowRight));
        assert_eq!(focused(&mut band), Some(0));
    }

    /// `items` stops 40 px tall in a vertical scrollable, as a rail.
    fn rail(items: usize, theme: &HyprnuxTheme) -> Element<'static, usize> {
        let entries = (0..items)
            .map(|i| focusable(Space::new().width(56.0).height(40.0), Some(i), 4.0, theme));
        rail_keys(
            scrollable(iced::widget::Column::with_children(entries)),
            theme,
        )
    }

    /// Down and Up step along a rail, stop at its ends, Home and End go to
    /// them, Left and Right do nothing there; a focus outside stays.
    #[test]
    fn the_rail_arrows_walk_the_rail_and_stop_at_its_ends() {
        let theme = HyprnuxTheme::new(true);
        let mut band = Harness::new(rail(4, &theme));
        band.operate(&mut FocusIndex::new(0));
        band.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut band), Some(1));
        band.press(key(Named::ArrowRight));
        assert_eq!(focused(&mut band), Some(1), "Right is not the rail's");
        band.press(key(Named::End));
        assert_eq!(focused(&mut band), Some(3));
        band.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut band), Some(3), "no wrap past the last");
        band.press(key(Named::Home));
        assert_eq!(focused(&mut band), Some(0));
        band.press(key(Named::ArrowUp));
        assert_eq!(focused(&mut band), Some(0), "no wrap before the first");

        let outside = focusable(Space::new().width(50.0).height(40.0), Some(9), 4.0, &theme);
        let mut page = Harness::new(row![outside, rail(3, &theme)].into());
        page.operate(&mut FocusIndex::new(0));
        page.press(key(Named::ArrowDown));
        assert_eq!(focused(&mut page), Some(0), "the focus is not the rail's");
    }

    /// The shelf keeps Left and Right only: Up, Down, Home and End are not
    /// its keys.
    #[test]
    fn the_shelf_takes_no_vertical_keys() {
        let theme = HyprnuxTheme::new(true);
        let mut band = Harness::new(shelf(3, &theme));
        band.operate(&mut FocusIndex::new(1));
        for named in [Named::ArrowDown, Named::ArrowUp, Named::Home, Named::End] {
            band.press(key(named));
            assert_eq!(focused(&mut band), Some(1), "{named:?}");
        }
    }

    /// The scrollable's offset as an operation sees it.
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
            self.0 = Some(translation.x);
        }
    }

    /// Stepping onto a card past the right edge scrolls the band just
    /// enough to show it with the margin.
    #[test]
    fn the_band_scrolls_to_show_the_focus() {
        let theme = HyprnuxTheme::new(true);
        let mut band = Harness::new(shelf(10, &theme));
        band.operate(&mut FocusIndex::new(5));
        band.press(key(Named::ArrowRight));
        let mut offset = Offset::default();
        band.operate(&mut offset);
        // Card 6 spans 600..700 px; 600 px show.
        assert_eq!(offset.0, Some(700.0 + theme.spacing().sm - 600.0));
    }
}
