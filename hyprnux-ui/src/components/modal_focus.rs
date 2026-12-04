//! Where the keyboard focus goes when a modal opens and closes,
//! around [`super::feedback::modal_overlay_maybe`]'s whole stack.
//!
//! - A dialog with a text field opens with its first one focused, however
//!   it was opened, so typing goes straight into it. A focus the dialog
//!   already has when it opens (a field's own autofocus) is left alone.
//! - Otherwise, opened from the keyboard, the dialog's first control takes
//!   the focus, with its ring. Opened with a click, nothing does, so no ring
//!   appears (a click never shows one) and the first Tab enters the dialog
//!   there.
//! - Closed, the control that had the focus when it opened takes it back,
//!   by its id when it has one that no other control shares, else (no
//!   id, a shared one, or it went with the dialog) by its rank among the
//!   page's Tab stops, and the scrollables holding
//!   it scroll to show it. A focus the
//!   app gave in the meantime (the gallery's thumbnail) is left alone.
//!
//! Only `modal_overlay_maybe` keeps the page in one tree across opening
//! and closing; a plain `modal_overlay` that the app drops on close has
//! nothing to give the focus back to.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::{keyboard, touch, window, Element, Event, Length, Rectangle, Size, Vector};

use crate::components::focus::{
    scroll_to_focus, FindFocusSlot, FocusFirst, FocusFirstTextEntry, FocusIndex, FocusProbe,
    FocusSlot,
};
use crate::theme::HyprnuxTheme;

/// `content` (the overlay's stack) with the modal focus rules above;
/// `open` is whether a dialog is in it.
pub(crate) fn modal_focus<'a, Message: 'a>(
    content: Element<'a, Message>,
    open: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(ModalFocus {
        content,
        open,
        margin: theme.spacing().sm,
    })
}

struct ModalFocus<'a, Message> {
    content: Element<'a, Message>,
    open: bool,
    /// Space kept around the focus given back, when it scrolls to it.
    margin: f32,
}

#[derive(Debug, Clone, Default)]
struct Watch {
    /// Whether a dialog was open at the last event.
    open: bool,
    /// The last input was a key, not a pointer.
    keyboard: bool,
    /// The page's focused control, kept while no dialog is open.
    trigger: Option<FocusSlot>,
}

impl<Message> ModalFocus<'_, Message> {
    fn operate_content(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    /// The page's control that had the focus takes it back, unless the app
    /// already focused something.
    fn give_back(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        trigger: FocusSlot,
    ) {
        let mut probe = FocusProbe::default();
        self.operate_content(tree, layout, renderer, &mut probe);
        if probe.focused {
            return;
        }
        // An id two controls share (two heroes' arrows) would focus both.
        let id = trigger.id.filter(|id| {
            let mut count = CountId(id, 0);
            self.operate_content(tree, layout, renderer, &mut count);
            count.1 == 1
        });
        if let Some(id) = id {
            self.operate_content(
                tree,
                layout,
                renderer,
                &mut iced::advanced::widget::operation::focusable::focus(id),
            );
        }
        // No id, or the control went with the dialog (the row it deleted):
        // the stop now at its rank, its neighbour.
        let mut probe = FocusProbe::default();
        self.operate_content(tree, layout, renderer, &mut probe);
        if !probe.focused {
            self.operate_content(tree, layout, renderer, &mut FocusIndex::new(trigger.index));
        }
        scroll_to_focus(
            &mut self.content,
            &mut tree.children[0],
            layout,
            renderer,
            self.margin,
        );
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ModalFocus<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Watch>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Watch::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.operate_content(tree, layout, renderer, operation);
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
        // Focus moves on a key, a press or a rebuilt tree (first seen on the
        // next frame); a pointer moving changes nothing.
        let watched = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed { .. })
                | Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Touch(touch::Event::FingerPressed { .. })
                | Event::Window(window::Event::RedrawRequested(_))
        );
        if watched {
            let mut watch = tree.state.downcast_ref::<Watch>().clone();
            match (watch.open, self.open) {
                // Just opened: into the dialog's first text field, else,
                // from the keyboard, its first control; a focus the dialog
                // already has (a field's autofocus) is left alone. The
                // page's own stops are hidden by then (`keyboard_guard`), so
                // every stop seen is the dialog's.
                (false, true) => {
                    let mut probe = FocusProbe::default();
                    self.operate_content(tree, layout, renderer, &mut probe);
                    if !probe.focused {
                        let mut text_entry = FocusFirstTextEntry::default();
                        self.operate_content(tree, layout, renderer, &mut text_entry);
                        if !text_entry.found && watch.keyboard {
                            let mut first = FocusFirst::default();
                            self.operate_content(tree, layout, renderer, &mut first);
                        }
                        shell.request_redraw();
                    }
                }
                // Just closed: back to the control that opened it.
                (true, false) => {
                    if let Some(trigger) = watch.trigger.take() {
                        self.give_back(tree, layout, renderer, trigger);
                        shell.request_redraw();
                    }
                }
                _ => {}
            }
            watch.open = self.open;
            match event {
                Event::Keyboard(_) => watch.keyboard = true,
                Event::Mouse(_) | Event::Touch(_) => watch.keyboard = false,
                _ => {}
            }
            *tree.state.downcast_mut::<Watch>() = watch;
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        // While closed, keep where the page's focus is after each input:
        // once a dialog is open the page's stops are hidden and can no
        // longer be asked. Only on an input, never on a frame, so an
        // animation does not walk the whole page every frame; a dialog
        // opens on an input, which comes after any focus a Task gave.
        let input = matches!(
            event,
            Event::Keyboard(_) | Event::Mouse(_) | Event::Touch(_)
        );
        if watched && input && !self.open {
            let mut find = FindFocusSlot::default();
            self.operate_content(tree, layout, renderer, &mut find);
            tree.state.downcast_mut::<Watch>().trigger = find.found;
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// Counts the focusable widgets with a given id.
struct CountId<'a>(&'a iced::widget::Id, usize);

impl Operation for CountId<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        if id == Some(self.0) {
            self.1 += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::focus::Focusable;
    use crate::components::modal_overlay_maybe;
    use iced::widget::Space;

    fn stop(name: &'static str, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let button = iced::widget::button(Space::new().width(80.0).height(30.0))
            .padding(0)
            .on_press(());
        Focusable::new(button, 4.0, theme)
            .on_activate(())
            .id(iced::widget::Id::new(name))
            .into()
    }

    fn view(open: bool, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let page = iced::widget::column![stop("page-0", theme), stop("page-1", theme)];
        let dialog = open
            .then(|| iced::widget::row![stop("dialog-0", theme), stop("dialog-1", theme)].into());
        modal_overlay_maybe(page, dialog, None, theme)
    }

    fn key_press() -> Event {
        let key = keyboard::Key::Named(keyboard::key::Named::Shift);
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })
    }

    struct Window {
        renderer: iced::Renderer,
        tree: Tree,
        node: layout::Node,
    }

    impl Window {
        fn new(element: &mut Element<'static, ()>) -> Self {
            let renderer = crate::internal::test_support::renderer();
            let mut tree = Tree::new(&*element);
            let node = element.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
            );
            Self {
                renderer,
                tree,
                node,
            }
        }

        /// A new view of the same window: diffed into the tree, laid out.
        fn rebuild(&mut self, element: &mut Element<'static, ()>) {
            element.as_widget().diff(&mut self.tree);
            self.node = element.as_widget_mut().layout(
                &mut self.tree,
                &self.renderer,
                &layout::Limits::new(Size::ZERO, Size::new(800.0, 600.0)),
            );
        }

        fn send(&mut self, element: &mut Element<'static, ()>, event: Event) {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&self.node),
                mouse::Cursor::Unavailable,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(Size::new(800.0, 600.0)),
            );
        }

        fn click(&mut self, element: &mut Element<'static, ()>, at: iced::Point) {
            for event in [
                mouse::Event::ButtonPressed(mouse::Button::Left),
                mouse::Event::ButtonReleased(mouse::Button::Left),
            ] {
                let mut messages = Vec::new();
                let mut shell = Shell::new(&mut messages);
                element.as_widget_mut().update(
                    &mut self.tree,
                    &Event::Mouse(event),
                    Layout::new(&self.node),
                    mouse::Cursor::Available(at),
                    &self.renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut shell,
                    &Rectangle::with_size(Size::new(800.0, 600.0)),
                );
            }
        }

        fn frame(&mut self, element: &mut Element<'static, ()>) {
            self.send(
                element,
                Event::Window(window::Event::RedrawRequested(std::time::Instant::now())),
            );
        }

        fn operate(&mut self, element: &mut Element<'static, ()>, operation: &mut dyn Operation) {
            element.as_widget_mut().operate(
                &mut self.tree,
                Layout::new(&self.node),
                &self.renderer,
                operation,
            );
        }

        /// The id of the focused stop, among those an operation can see.
        fn focused(&mut self, element: &mut Element<'static, ()>) -> Option<iced::widget::Id> {
            let mut find = FindFocusSlot::default();
            self.operate(element, &mut find);
            find.found.and_then(|slot| slot.id)
        }
    }

    /// From the keyboard: the page's second stop has the focus, a key goes
    /// by, the dialog opens and its first stop takes the focus; the dialog
    /// closes and the page's second stop has it back.
    #[test]
    fn the_focus_enters_the_dialog_and_comes_back_to_its_trigger() {
        let theme = HyprnuxTheme::new(true);
        let mut closed = view(false, &theme);
        let mut window = Window::new(&mut closed);
        window.operate(
            &mut closed,
            &mut iced::advanced::widget::operation::focusable::focus(iced::widget::Id::new(
                "page-1",
            )),
        );
        window.send(&mut closed, key_press());

        let mut open = view(true, &theme);
        window.rebuild(&mut open);
        window.frame(&mut open);
        assert_eq!(
            window.focused(&mut open),
            Some(iced::widget::Id::new("dialog-0"))
        );
        // A key in the dialog: the page's focus is cleared under it.
        window.send(&mut open, key_press());

        let mut closed = view(false, &theme);
        window.rebuild(&mut closed);
        window.frame(&mut closed);
        assert_eq!(
            window.focused(&mut closed),
            Some(iced::widget::Id::new("page-1"))
        );
    }

    /// The ranks of the focused stops.
    #[derive(Default)]
    struct FocusedRanks(Vec<usize>, usize);

    impl Operation for FocusedRanks {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            _id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn iced::advanced::widget::operation::Focusable,
        ) {
            if state.is_focused() {
                self.0.push(self.1);
            }
            self.1 += 1;
        }
    }

    /// Two heroes, whose arrows share their ids: a dialog opened from the
    /// second hero's Next gives the focus back to that one only, by rank.
    #[test]
    fn a_shared_id_gives_the_focus_back_by_rank() {
        let theme = HyprnuxTheme::new(true);
        let view = |open: bool| -> Element<'static, ()> {
            let hero = || {
                let slides = (0..3)
                    .map(|n| crate::components::HeroSlide {
                        image: crate::components::RemoteImageState::Loading,
                        title: format!("Slide {n}"),
                        subtitle: None,
                        action: None,
                    })
                    .collect();
                crate::components::hero(slides, 1, |_| (), 0.0, &theme)
            };
            let page = iced::widget::column![hero(), hero()];
            let dialog = open.then(|| stop("dialog-0", &theme));
            modal_overlay_maybe(page, dialog, None, &theme)
        };
        // Each hero on its middle slide: Previous, Next, the dots. The
        // second hero's Next is the fifth stop.
        let mut closed = view(false);
        let mut window = Window::new(&mut closed);
        window.operate(&mut closed, &mut FocusIndex::new(4));
        window.send(&mut closed, key_press());

        let mut open = view(true);
        window.rebuild(&mut open);
        window.frame(&mut open);
        window.send(&mut open, key_press());

        let mut closed = view(false);
        window.rebuild(&mut closed);
        window.frame(&mut closed);
        let mut ranks = FocusedRanks::default();
        window.operate(&mut closed, &mut ranks);
        assert_eq!(ranks.0, vec![4]);
    }

    /// The control that opened the dialog is gone when it closes (the row
    /// it deleted): its neighbour, now at its rank, takes the focus.
    #[test]
    fn a_trigger_gone_with_the_dialog_hands_the_focus_to_its_neighbour() {
        let theme = HyprnuxTheme::new(true);
        let mut closed = view(false, &theme);
        let mut window = Window::new(&mut closed);
        window.operate(
            &mut closed,
            &mut iced::advanced::widget::operation::focusable::focus(iced::widget::Id::new(
                "page-0",
            )),
        );
        window.send(&mut closed, key_press());

        let mut open = view(true, &theme);
        window.rebuild(&mut open);
        window.frame(&mut open);
        window.send(&mut open, key_press());

        // "page-0" was deleted: the page now starts at "page-1".
        let page = iced::widget::column![stop("page-1", &theme)];
        let mut closed: Element<'static, ()> = modal_overlay_maybe(page, None, None, &theme);
        window.rebuild(&mut closed);
        window.frame(&mut closed);
        assert_eq!(
            window.focused(&mut closed),
            Some(iced::widget::Id::new("page-1"))
        );
    }

    fn field(name: &'static str) -> Element<'static, ()> {
        iced::widget::text_input("", "")
            .on_input(|_| ())
            .id(iced::widget::Id::new(name))
            .width(120.0)
            .into()
    }

    fn secret(name: &'static str, autofocus: bool, theme: &HyprnuxTheme) -> Element<'static, ()> {
        let input: &'static crate::primitives::SecretInput =
            Box::leak(Box::new(crate::primitives::SecretInput::new(32)));
        let options = crate::primitives::SecretFieldOptions {
            id: Some(iced::widget::Id::new(name)),
            autofocus,
            ..Default::default()
        };
        crate::primitives::secret_field(input, options, (), None, theme)
    }

    /// The page (two stops, a text field) and, when given, a dialog.
    fn view_with(
        dialog: Option<Element<'static, ()>>,
        theme: &HyprnuxTheme,
    ) -> Element<'static, ()> {
        let page = iced::widget::column![stop("page-0", theme), stop("page-1", theme)]
            .push(field("page-field"));
        modal_overlay_maybe(page, dialog, None, theme)
    }

    /// Opens `dialog` over the page by a click on the page's second stop
    /// (`keyboard: false`) or after a key, and says what has the focus.
    fn open_with(
        dialog: impl Fn() -> Element<'static, ()>,
        keyboard: bool,
        theme: &HyprnuxTheme,
    ) -> Option<iced::widget::Id> {
        let mut closed = view_with(None, theme);
        let mut window = Window::new(&mut closed);
        window.click(&mut closed, iced::Point::new(40.0, 45.0));
        if keyboard {
            window.send(&mut closed, key_press());
        }
        let mut open = view_with(Some(dialog()), theme);
        window.rebuild(&mut open);
        window.frame(&mut open);
        window.focused(&mut open)
    }

    /// A dialog with a text field opens with its first field focused, after
    /// a click as after a key, never the button before it.
    #[test]
    fn a_dialog_with_a_text_field_opens_with_it_focused() {
        let theme = HyprnuxTheme::new(true);
        let dialog = || {
            iced::widget::column![stop("dialog-0", &theme), field("name"), field("other")].into()
        };
        for keyboard in [false, true] {
            assert_eq!(
                open_with(dialog, keyboard, &theme),
                Some(iced::widget::Id::new("name")),
                "opened from the keyboard: {keyboard}"
            );
        }
    }

    /// The secret field counts as a text field.
    #[test]
    fn a_secret_field_takes_the_focus_too() {
        let theme = HyprnuxTheme::new(true);
        let dialog = || {
            iced::widget::column![stop("dialog-0", &theme), secret("pass", false, &theme)].into()
        };
        assert_eq!(
            open_with(dialog, false, &theme),
            Some(iced::widget::Id::new("pass"))
        );
    }

    /// A field's own autofocus wins over the first text field.
    #[test]
    fn a_field_s_own_autofocus_is_left_alone() {
        let theme = HyprnuxTheme::new(true);
        let dialog = || iced::widget::column![field("name"), secret("pass", true, &theme)].into();
        assert_eq!(
            open_with(dialog, false, &theme),
            Some(iced::widget::Id::new("pass"))
        );
    }

    /// The page's text field, hidden under the dialog, takes no part: a
    /// dialog without a text field opened with a click focuses nothing.
    #[test]
    fn the_page_s_text_field_does_not_count() {
        let theme = HyprnuxTheme::new(true);
        let dialog = || iced::widget::row![stop("dialog-0", &theme)].into();
        assert_eq!(open_with(dialog, false, &theme), None);
        assert_eq!(
            open_with(dialog, true, &theme),
            Some(iced::widget::Id::new("dialog-0"))
        );
    }

    /// With a click: the clicked control has the focus without a ring;
    /// the dialog opens with nothing focused (no ring for a click), and on
    /// close the clicked control has the focus back.
    #[test]
    fn a_click_opens_the_dialog_without_a_focus() {
        let theme = HyprnuxTheme::new(true);
        let mut closed = view(false, &theme);
        let mut window = Window::new(&mut closed);
        // A click on the second stop (80 x 30, under the first): it takes
        // the focus, without a ring.
        window.click(&mut closed, iced::Point::new(40.0, 45.0));
        assert_eq!(
            window.focused(&mut closed),
            Some(iced::widget::Id::new("page-1"))
        );

        let mut open = view(true, &theme);
        window.rebuild(&mut open);
        window.frame(&mut open);
        assert_eq!(window.focused(&mut open), None);
        window.send(&mut open, key_press());

        let mut closed = view(false, &theme);
        window.rebuild(&mut closed);
        window.frame(&mut closed);
        assert_eq!(
            window.focused(&mut closed),
            Some(iced::widget::Id::new("page-1"))
        );
    }
}
