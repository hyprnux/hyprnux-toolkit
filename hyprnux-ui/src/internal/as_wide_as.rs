//! Keeps an element at least as wide as another one that is never drawn:
//! a control whose states draw different content keeps one width, the
//! widest state's, so its neighbours never move when the state changes
//! (`components::install_button`).
//!
//! A `Stack` sizes to its base layer only, and a zero-height text measures
//! zero wide, so neither can hold a width they do not draw; this lays the
//! measure out for its width and discards it.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector};

/// `shown`, centered in the width of whichever is wider of `shown` and
/// `measure`, at `shown`'s height. `measure` is laid out only, never drawn
/// or sent events.
pub(crate) fn as_wide_as<'a, Message: 'a>(
    measure: impl Into<Element<'a, Message>>,
    shown: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(AsWideAs {
        measure: measure.into(),
        shown: shown.into(),
    })
}

struct AsWideAs<'a, Message> {
    measure: Element<'a, Message>,
    shown: Element<'a, Message>,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for AsWideAs<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.shown), Tree::new(&self.measure)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.shown, &self.measure]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let shown = self
            .shown
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let measure = self
            .measure
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, limits);
        let width = shown.size().width.max(measure.size().width);
        let height = shown.size().height;
        let x = (width - shown.size().width) / 2.0;
        layout::Node::with_children(
            Size::new(width, height),
            vec![shown.move_to(Point::new(x, 0.0))],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(shown) = layout.children().next() {
            self.shown
                .as_widget_mut()
                .operate(&mut tree.children[0], shown, renderer, operation);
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
        if let Some(shown) = layout.children().next() {
            self.shown.as_widget_mut().update(
                &mut tree.children[0],
                event,
                shown,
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
        if let Some(shown) = layout.children().next() {
            self.shown.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                shown,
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
            .map(|shown| {
                self.shown.as_widget().mouse_interaction(
                    &tree.children[0],
                    shown,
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
        let shown = layout.children().next()?;
        self.shown.as_widget_mut().overlay(
            &mut tree.children[0],
            shown,
            renderer,
            viewport,
            translation,
        )
    }
}
