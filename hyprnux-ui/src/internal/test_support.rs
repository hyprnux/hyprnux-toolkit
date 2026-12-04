//! What the crate's widget tests share: a renderer that needs no GPU, a
//! harness that lays a widget out once and sends it keys and operations,
//! and the operations and keys those tests use.

use iced::advanced::widget::{operation::Focusable, Operation, Tree};
use iced::advanced::{clipboard, layout, Layout, Shell};
use iced::keyboard::{self, key};
use iced::{mouse, Element, Event, Rectangle, Size};

/// The room a [`Harness`] lays its widget out in.
const ROOM: Size = Size::new(600.0, 200.0);

/// The software renderer, default font at 14 px.
pub(crate) fn renderer() -> iced::Renderer {
    crate::render_golden::renderer()
}

/// A named key: `key(Named::Enter)`.
pub(crate) fn key(named: key::Named) -> keyboard::Key {
    keyboard::Key::Named(named)
}

/// A widget under test: its tree and layout in 600 × 200 px, and a way
/// to send it events and operations.
pub(crate) struct Harness<Message: 'static> {
    element: Element<'static, Message>,
    tree: Tree,
    node: layout::Node,
}

impl<Message: 'static> Harness<Message> {
    pub(crate) fn new(mut element: Element<'static, Message>) -> Self {
        let mut tree = Tree::new(&element);
        let node = lay_out(&mut element, &mut tree);
        Self {
            element,
            tree,
            node,
        }
    }

    /// A new view of the same widget, keeping its tree.
    pub(crate) fn rebuild(&mut self, mut element: Element<'static, Message>) {
        element.as_widget().diff(&mut self.tree);
        self.node = lay_out(&mut element, &mut self.tree);
        self.element = element;
    }

    pub(crate) fn operate(&mut self, operation: &mut dyn Operation) {
        self.element.as_widget_mut().operate(
            &mut self.tree,
            Layout::new(&self.node),
            &renderer(),
            operation,
        );
    }

    /// How many Tab stops the widget has.
    pub(crate) fn stops(&mut self) -> usize {
        let mut count = Stops(0);
        self.operate(&mut count);
        count.0
    }

    /// Whether something inside has the focus.
    pub(crate) fn focused(&mut self) -> bool {
        let mut probe = crate::components::focus::FocusProbe::default();
        self.operate(&mut probe);
        probe.focused
    }

    /// Sends `event`, with `clipboard` as the clipboard: the messages it
    /// published.
    pub(crate) fn send(
        &mut self,
        event: Event,
        clipboard: &mut dyn iced::advanced::Clipboard,
    ) -> Vec<Message> {
        let mut messages = Vec::new();
        self.element.as_widget_mut().update(
            &mut self.tree,
            &event,
            Layout::new(&self.node),
            mouse::Cursor::Unavailable,
            &renderer(),
            clipboard,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(ROOM),
        );
        messages
    }

    /// Presses `key`: the messages it published.
    pub(crate) fn press(&mut self, key: keyboard::Key) -> Vec<Message> {
        let mut messages = Vec::new();
        self.element.as_widget_mut().update(
            &mut self.tree,
            &Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            }),
            Layout::new(&self.node),
            mouse::Cursor::Unavailable,
            &renderer(),
            &mut clipboard::Null,
            &mut Shell::new(&mut messages),
            &Rectangle::with_size(ROOM),
        );
        messages
    }
}

fn lay_out<Message>(element: &mut Element<'static, Message>, tree: &mut Tree) -> layout::Node {
    element
        .as_widget_mut()
        .layout(tree, &renderer(), &layout::Limits::new(Size::ZERO, ROOM))
}

/// Counts Tab stops.
pub(crate) struct Stops(pub(crate) usize);

impl Operation for Stops {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        _state: &mut dyn Focusable,
    ) {
        self.0 += 1;
    }
}
