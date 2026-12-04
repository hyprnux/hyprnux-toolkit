//! A text field that shows a long value cut with "…" while it is not being
//! edited, and the whole value once it has the focus: a path, a
//! command line.
//!
//! ```ignore
//! primitives::text_field_cut("Folder", &path, Cut::Middle, Message::PathChanged, &theme)
//! ```
//!
//! Editing always works on the whole value: the field only shows the cut
//! while it has no focus, so typing, pasting and selecting never see the
//! "…". A click on the cut text puts the caret (or the word it selects) on
//! the same letters of the whole value; Tab puts it at the end.

use std::rc::Rc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::text_input::{self, cursor as caret, Value};
use iced::{Element, Event, Font, Length, Rectangle, Size, Vector};

use crate::internal::text_fade::{cut_range, line_width, with_ellipsis, Cut};
use crate::theme::HyprnuxTheme;

type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;

/// [`super::text_field`] that shows `value` cut at `cut` while it has no
/// focus. See the module's doc.
pub fn text_field_cut<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    cut: Cut,
    on_change: impl Fn(String) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let field = TextFieldCut::new(
        Look {
            placeholder: placeholder.to_string(),
            font: theme.fonts().text,
            size: theme.typography().body,
            padding: theme.spacing().xs,
            style: Rc::new(theme.input_style(false)),
            on_change: Rc::new(on_change),
        },
        value.to_string(),
        cut,
    );
    super::input::fixed_height(Element::new(field), theme)
}

type Style<'a> = Rc<dyn Fn(&iced::Theme, text_input::Status) -> text_input::Style + 'a>;

/// Everything the inner `text_input` is built from, but its value.
struct Look<'a, Message> {
    placeholder: String,
    font: Font,
    size: f32,
    padding: f32,
    style: Style<'a>,
    on_change: Rc<dyn Fn(String) -> Message + 'a>,
}

struct TextFieldCut<'a, Message> {
    look: Look<'a, Message>,
    value: String,
    cut: Cut,
    /// The inner field, showing `shown`.
    input: Element<'a, Message>,
    /// The bytes of `value` the inner field shows as "…", if any.
    shown: Option<std::ops::Range<usize>>,
}

impl<'a, Message: Clone + 'a> TextFieldCut<'a, Message> {
    fn new(look: Look<'a, Message>, value: String, cut: Cut) -> Self {
        let input = build(&look, &value);
        Self {
            look,
            value,
            cut,
            input,
            shown: None,
        }
    }

    /// The inner field shows `value` with `range` cut (none: whole).
    fn show(&mut self, tree: &mut Tree, range: Option<std::ops::Range<usize>>) {
        if range == self.shown {
            return;
        }
        let text = match &range {
            Some(range) => with_ellipsis(&self.value, range.clone()),
            None => self.value.clone(),
        };
        self.input = build(&self.look, &text);
        tree.diff(self.input.as_widget());
        self.shown = range;
    }

    /// Once the inner field has the focus, it shows the whole value at
    /// once, before it takes a key: its caret (or selection) moves from the
    /// cut text onto the same letters of the whole value. Whatever brought
    /// the focus (a click, Tab, an app's focus task, none of which lays the
    /// field out again first). True when it switched: the layout is stale.
    fn reveal(&mut self, tree: &mut Tree) -> bool {
        let focused = input_state(&mut tree.children[0]).is_focused();
        let state = tree.state.downcast_mut::<State>();
        let Some(range) = state.shown.clone().filter(|_| focused) else {
            return false;
        };
        *state = State {
            focused: true,
            shown: None,
            stale: true,
        };
        let input = input_state(&mut tree.children[0]);
        let shown = Value::new(&with_ellipsis(&self.value, range.clone()));
        match input.cursor().state(&shown) {
            caret::State::Index(index) => {
                input.move_cursor_to(whole_index(&self.value, &range, index));
            }
            caret::State::Selection { start, end } => input.select_range(
                whole_index(&self.value, &range, start),
                whole_index(&self.value, &range, end),
            ),
        }
        self.show(&mut tree.children[0], None);
        true
    }
}

fn build<'a, Message: Clone + 'a>(look: &Look<'a, Message>, value: &str) -> Element<'a, Message> {
    let style = look.style.clone();
    let on_change = look.on_change.clone();
    iced::widget::text_input(&look.placeholder, value)
        .on_input(move |value| on_change(value))
        .font(look.font)
        .size(look.size)
        .padding(look.padding)
        .style(move |theme: &iced::Theme, status| style(theme, status))
        .into()
}

/// What the field last showed: whether the inner field had the focus, the
/// bytes of the value it shows as "…", if any, and whether that changed
/// since the last layout.
#[derive(Default)]
struct State {
    focused: bool,
    shown: Option<std::ops::Range<usize>>,
    stale: bool,
}

fn input_state(tree: &mut Tree) -> &mut text_input::State<Paragraph> {
    tree.state.downcast_mut::<text_input::State<Paragraph>>()
}

/// Where grapheme `index` of the cut text (`value` with `range` shown as
/// "…") falls in the whole `value`: the same letter before the "…", the
/// same letter counted from the end after it.
fn whole_index(value: &str, range: &std::ops::Range<usize>, index: usize) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    let head = value[..range.start].graphemes(true).count();
    let tail = value[range.end..].graphemes(true).count();
    let total = value.graphemes(true).count();
    if index <= head {
        index
    } else {
        (total - tail + (index - head - 1)).min(total)
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, iced::Theme, iced::Renderer>
    for TextFieldCut<'a, Message>
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.input)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.input));
    }

    fn size(&self) -> Size<Length> {
        self.input.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let focused = input_state(&mut tree.children[0]).is_focused();
        let range = if focused {
            None
        } else {
            let room = limits.width(Length::Fill).max().width - 2.0 * self.look.padding;
            let (font, size) = (self.look.font, self.look.size);
            cut_range(&self.value, room, self.cut, |text| {
                line_width(text, font, size)
            })
        };
        self.show(&mut tree.children[0], range);
        *tree.state.downcast_mut::<State>() = State {
            focused,
            shown: self.shown.clone(),
            stale: false,
        };
        self.input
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
        self.input
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
        // A focus operation (Tab, an app's focus task) is followed by no
        // layout: the next event asks for one.
        self.reveal(tree);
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
        // The whole value before the first key, whatever brought the focus.
        let mut stale = self.reveal(tree) || tree.state.downcast_ref::<State>().stale;
        self.input.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // A click brings the focus here; the focus can also leave.
        stale |= self.reveal(tree);
        let focused = input_state(&mut tree.children[0]).is_focused();
        stale |= focused != tree.state.downcast_ref::<State>().focused;
        if stale {
            shell.invalidate_layout();
            shell.request_redraw();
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
        self.input.as_widget().draw(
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
        self.input.as_widget().mouse_interaction(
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
        self.input.as_widget_mut().overlay(
            &mut tree.children[0],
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
    use crate::internal::test_support::renderer;
    use iced::keyboard;
    use iced::Point;

    const PATH: &str =
        "/home/someone/Documents/Projects/hyprnux/exports/2026/october/report-final.pdf";

    fn field(theme: &HyprnuxTheme) -> Element<'static, String> {
        text_field_cut("Folder", PATH, Cut::Middle, |value| value, theme)
    }

    fn lay_out(field: &mut Element<'static, String>, tree: &mut Tree) -> layout::Node {
        field.as_widget_mut().layout(
            tree,
            &renderer(),
            &layout::Limits::new(Size::ZERO, Size::new(300.0, 100.0)),
        )
    }

    /// The cut field's own state (`fixed_height`'s container shares it).
    fn shows_cut(tree: &Tree) -> bool {
        tree.state.downcast_ref::<State>().shown.is_some()
    }

    fn caret(tree: &mut Tree) -> cursor_index::Caret {
        let input = input_state(&mut tree.children[0]);
        match input.cursor().state(&Value::new(PATH)) {
            caret::State::Index(index) => cursor_index::Caret::At(index),
            caret::State::Selection { start, end } => cursor_index::Caret::Range(start, end),
        }
    }

    mod cursor_index {
        #[derive(Debug, PartialEq)]
        pub(super) enum Caret {
            At(usize),
            Range(usize, usize),
        }
    }

    fn send(
        field: &mut Element<'static, String>,
        tree: &mut Tree,
        node: &layout::Node,
        event: Event,
        at: Point,
    ) -> (Vec<String>, bool) {
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        field.as_widget_mut().update(
            tree,
            &event,
            Layout::new(node),
            mouse::Cursor::Available(at),
            &renderer(),
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &Rectangle::with_size(Size::new(300.0, 100.0)),
        );
        let relaid = shell.is_layout_invalid();
        (messages, relaid)
    }

    fn click() -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    /// Cut without the focus; a click near its end puts the caret near
    /// the end of the whole value, which then shows whole and takes the
    /// typing; a click away cuts it again.
    #[test]
    fn the_value_is_cut_until_the_field_is_edited_and_the_caret_lands_on_the_same_letters() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let mut field = field(&theme);
        let mut tree = Tree::new(&field);
        let node = lay_out(&mut field, &mut tree);
        assert!(shows_cut(&tree), "cut without the focus");

        // Just inside the right edge: the end of the cut text.
        let bounds = node.bounds();
        let end = Point::new(bounds.width - 12.0, bounds.height / 2.0);
        let (_, relaid) = send(&mut field, &mut tree, &node, click(), end);
        assert!(relaid, "the focus asks for a new layout");
        let node = lay_out(&mut field, &mut tree);
        assert!(!shows_cut(&tree), "whole while edited");
        let total = PATH.len();
        let cursor_index::Caret::At(index) = caret(&mut tree) else {
            panic!("a click puts a caret")
        };
        assert!(
            index + 3 >= total,
            "the caret is by the end: {index} of {total}"
        );

        let (typed, _) = send(
            &mut field,
            &mut tree,
            &node,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Character("x".into()),
                modified_key: keyboard::Key::Character("x".into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: Some("x".into()),
                repeat: false,
            }),
            end,
        );
        let mut expected = PATH.to_string();
        expected.insert(index, 'x');
        assert_eq!(typed, [expected], "typing edits the whole value");

        let (_, relaid) = send(&mut field, &mut tree, &node, click(), Point::new(5.0, 90.0));
        assert!(relaid, "so does its leaving");
        lay_out(&mut field, &mut tree);
        assert!(shows_cut(&tree), "cut again once the focus leaves");
    }

    fn key_x() -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Character("x".into()),
            modified_key: keyboard::Key::Character("x".into()),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: Some("x".into()),
            repeat: false,
        })
    }

    /// Focus brought by an operation (Tab, an app's focus task) comes with
    /// no layout: the first key still edits the whole value, at its end.
    #[test]
    fn a_key_after_a_focus_task_edits_the_whole_value() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let inside = Point::new(10.0, 10.0);

        // Through an operation: the field shows the whole value at once.
        let mut field = field(&theme);
        let mut tree = Tree::new(&field);
        let node = lay_out(&mut field, &mut tree);
        assert!(shows_cut(&tree));
        field.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer(),
            &mut crate::components::focus::FocusIndex::new(0),
        );
        assert!(!shows_cut(&tree), "whole as soon as it has the focus");
        let (typed, relaid) = send(&mut field, &mut tree, &node, key_x(), inside);
        assert_eq!(typed, [format!("{PATH}x")]);
        assert!(relaid, "the stale layout is redone");

        // However the focus came, the key never sees the cut text.
        let mut field = self::field(&theme);
        let mut tree = Tree::new(&field);
        let node = lay_out(&mut field, &mut tree);
        input_state(&mut tree.children[0]).focus();
        let (typed, _) = send(&mut field, &mut tree, &node, key_x(), inside);
        assert_eq!(typed, [format!("{PATH}x")]);
    }

    /// A field wide enough for its value never shows a cut.
    #[test]
    fn a_value_that_fits_is_never_cut() {
        crate::fonts::load_vendored_for_tests();
        let theme = HyprnuxTheme::new(true);
        let mut field = text_field_cut("Folder", "/home", Cut::Middle, |value| value, &theme);
        let mut tree = Tree::new(&field);
        lay_out(&mut field, &mut tree);
        assert!(!shows_cut(&tree));
    }

    /// Before the "…" a letter keeps its place; after it, it keeps its
    /// place from the end; on the "…", the cut part's start.
    #[test]
    fn a_place_in_the_cut_text_is_the_same_letter_in_the_whole_value() {
        // "abcdefghij" shown as "abc…hij": bytes 3..7 cut.
        let range = 3..7;
        assert_eq!(whole_index("abcdefghij", &range, 0), 0);
        assert_eq!(whole_index("abcdefghij", &range, 3), 3, "before the …");
        assert_eq!(whole_index("abcdefghij", &range, 4), 7, "after the …");
        assert_eq!(whole_index("abcdefghij", &range, 7), 10, "the end");
        assert_eq!(whole_index("abcdefghij", &range, 9), 10, "never past it");
    }
}
