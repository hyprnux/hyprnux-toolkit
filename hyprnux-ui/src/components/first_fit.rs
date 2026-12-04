//! [`first_fit`] and [`first_fit_by`]: the first of several alternatives
//! that fits the width it's given, for a control with a compact fallback
//! (a segmented control that doesn't fit becomes a dropdown
//! instead of clipping its last option; a section's tabs go under their
//! label, then become a dropdown).

use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell, Widget};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// The room a [`first_fit_by`] candidate leaves its probe, given the
/// width the whole candidate gets.
pub type Room<'a> = Box<dyn Fn(f32) -> f32 + 'a>;

/// The first of `candidates` whose natural width (laid out unbounded, as
/// `caption_actions_bar` measures its actions) fits the width it's given;
/// the last one when none does, never measured. Order them widest first:
/// a segmented control, then its dropdown.
///
/// Only the chosen candidate is laid out, drawn, receives events and is
/// operated on (focus, scrolling). Each keeps its own widget state across
/// frames, except the one being left: its state resets when another is
/// chosen, so a dropdown open when the row widened doesn't reopen by
/// itself when it narrows again.
///
/// It takes the chosen candidate's size and reports `Shrink`, so the
/// width it chooses against is its parent's: in a `row`, what the row
/// gives a `Shrink` child. A candidate that is `Fill` has no natural
/// width and never fits: judge whole rows with [`first_fit_by`].
pub fn first_fit<'a, Message: 'a>(candidates: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    assert!(
        !candidates.is_empty(),
        "first_fit needs at least one candidate"
    );
    Element::new(FirstFit {
        elements: candidates,
        judge: Judge::Natural,
    })
}

/// [`first_fit`] for candidates that are whole rows (`Fill`, so with no
/// natural width of their own): each is judged by whether the room it
/// would leave `probe` ([`Room`], from the width the candidate gets) holds
/// `probe`'s natural width. `probe` is measured once per layout and never
/// drawn: pass a twin of the control the rows lay out (the segments).
/// `last` is always accepted, the rendering that fits any width (a row
/// with a `Fill` dropdown).
///
/// Same state rules as [`first_fit`]. It sizes as its first candidate, so
/// where that one fits nothing around it moves.
pub fn first_fit_by<'a, Message: 'a>(
    probe: Element<'a, Message>,
    candidates: Vec<(Element<'a, Message>, Room<'a>)>,
    last: Element<'a, Message>,
) -> Element<'a, Message> {
    let (mut elements, rooms): (Vec<_>, Vec<_>) = candidates.into_iter().unzip();
    elements.push(last);
    elements.push(probe);
    Element::new(FirstFit {
        elements,
        judge: Judge::Probe(rooms),
    })
}

/// How [`FirstFit`] judges its candidates.
enum Judge<'a> {
    /// Each by its own natural width ([`first_fit`]).
    Natural,
    /// Each but the last by the room it leaves the probe
    /// ([`first_fit_by`]); the probe is the last element.
    Probe(Vec<Room<'a>>),
}

struct FirstFit<'a, Message> {
    /// The candidates, the last one included, then the probe for
    /// [`Judge::Probe`].
    elements: Vec<Element<'a, Message>>,
    judge: Judge<'a>,
}

/// Which candidate the last layout chose.
#[derive(Default)]
struct State {
    chosen: Option<usize>,
}

impl<Message> FirstFit<'_, Message> {
    fn chosen(tree: &Tree) -> usize {
        tree.state.downcast_ref::<State>().chosen.unwrap_or(0)
    }

    /// How many candidates there are, the last included, the probe not.
    fn count(&self) -> usize {
        match &self.judge {
            Judge::Natural => self.elements.len(),
            Judge::Probe(rooms) => rooms.len() + 1,
        }
    }

    /// The first candidate that fits `width`, else the last.
    fn choose(&mut self, tree: &mut Tree, renderer: &iced::Renderer, width: f32) -> usize {
        let last = self.count() - 1;
        let unbounded = layout::Limits::new(Size::ZERO, Size::INFINITE);
        let mut natural = |elements: &mut [Element<'_, Message>], index: usize| {
            elements[index]
                .as_widget_mut()
                .layout(&mut tree.children[index], renderer, &unbounded)
                .size()
                .width
        };
        match &self.judge {
            Judge::Natural => (0..last)
                .find(|&index| natural(&mut self.elements, index) <= width)
                .unwrap_or(last),
            Judge::Probe(rooms) => {
                let mut probe = None;
                (0..last)
                    .find(|&index| {
                        let probe =
                            *probe.get_or_insert_with(|| natural(&mut self.elements, last + 1));
                        probe <= rooms[index](width)
                    })
                    .unwrap_or(last)
            }
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for FirstFit<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.elements.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.elements);
    }

    fn size(&self) -> Size<Length> {
        match self.judge {
            Judge::Natural => Size::new(Length::Shrink, Length::Shrink),
            Judge::Probe(_) => self.elements[0].as_widget().size(),
        }
    }

    fn size_hint(&self) -> Size<Length> {
        match self.judge {
            Judge::Natural => self.size(),
            Judge::Probe(_) => self.elements[0].as_widget().size_hint(),
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let chosen = self.choose(tree, renderer, limits.max().width);

        let state = tree.state.downcast_mut::<State>();
        let left = state.chosen.filter(|&previous| previous != chosen);
        state.chosen = Some(chosen);
        // `get`: a tree diffed from a longer list may name a candidate
        // this one doesn't have.
        if let Some((element, state)) =
            left.and_then(|left| Some((self.elements.get(left)?, tree.children.get_mut(left)?)))
        {
            *state = Tree::new(element);
        }

        let node = self.elements[chosen].as_widget_mut().layout(
            &mut tree.children[chosen],
            renderer,
            limits,
        );
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let chosen = Self::chosen(tree);
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        self.elements[chosen].as_widget_mut().operate(
            &mut tree.children[chosen],
            child_layout,
            renderer,
            operation,
        );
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
        let chosen = Self::chosen(tree);
        let Some(child_layout) = layout.children().next() else {
            return;
        };
        self.elements[chosen].as_widget_mut().update(
            &mut tree.children[chosen],
            event,
            child_layout,
            cursor,
            renderer,
            clipboard,
            shell,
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
        let chosen = Self::chosen(tree);
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::None, |child_layout| {
                self.elements[chosen].as_widget().mouse_interaction(
                    &tree.children[chosen],
                    child_layout,
                    cursor,
                    viewport,
                    renderer,
                )
            })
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
        let chosen = Self::chosen(tree);
        if let Some(child_layout) = layout.children().next() {
            self.elements[chosen].as_widget().draw(
                &tree.children[chosen],
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let chosen = Self::chosen(tree);
        let child_layout = layout.children().next()?;
        self.elements[chosen].as_widget_mut().overlay(
            &mut tree.children[chosen],
            child_layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::Space;

    /// Lays `element` out `width` px wide, the way a parent would.
    fn laid_out(element: &mut Element<'_, ()>, tree: &mut Tree, width: f32) -> layout::Node {
        let renderer = crate::internal::test_support::renderer();
        element.as_widget_mut().layout(
            tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 100.0)),
        )
    }

    fn candidates() -> Element<'static, ()> {
        first_fit(vec![
            Space::new().width(300.0).height(10.0).into(),
            Space::new().width(120.0).height(20.0).into(),
        ])
    }

    #[test]
    fn it_takes_the_first_that_fits_and_the_last_when_none_does() {
        let mut element = candidates();
        let mut tree = Tree::new(&element);
        assert_eq!(
            laid_out(&mut element, &mut tree, 400.0).size(),
            Size::new(300.0, 10.0)
        );
        assert_eq!(FirstFit::<()>::chosen(&tree), 0);
        assert_eq!(
            laid_out(&mut element, &mut tree, 200.0).size(),
            Size::new(120.0, 20.0)
        );
        assert_eq!(FirstFit::<()>::chosen(&tree), 1);
        // Too narrow for either: the last one, laid out in what there is.
        laid_out(&mut element, &mut tree, 50.0);
        assert_eq!(FirstFit::<()>::chosen(&tree), 1);
    }

    /// A fixed-size widget counting its layouts in its own state.
    struct Counted(f32);

    impl Widget<(), iced::Theme, iced::Renderer> for Counted {
        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<u32>()
        }
        fn state(&self) -> tree::State {
            tree::State::new(0_u32)
        }
        fn size(&self) -> Size<Length> {
            Size::new(Length::Shrink, Length::Shrink)
        }
        fn layout(
            &mut self,
            tree: &mut Tree,
            _: &iced::Renderer,
            _: &layout::Limits,
        ) -> layout::Node {
            *tree.state.downcast_mut::<u32>() += 1;
            layout::Node::new(Size::new(self.0, 10.0))
        }
        fn draw(
            &self,
            _: &Tree,
            _: &mut iced::Renderer,
            _: &iced::Theme,
            _: &renderer::Style,
            _: Layout<'_>,
            _: mouse::Cursor,
            _: &Rectangle,
        ) {
        }
    }

    fn layouts(tree: &Tree, index: usize) -> u32 {
        *tree.children[index].state.downcast_ref::<u32>()
    }

    #[test]
    fn only_the_candidate_being_left_loses_its_state() {
        let mut element = first_fit(vec![
            Element::new(Counted(300.0)),
            Element::new(Counted(120.0)),
        ]);
        let mut tree = Tree::new(&element);
        laid_out(&mut element, &mut tree, 400.0);
        laid_out(&mut element, &mut tree, 400.0);
        // Measured, then laid out, twice; the fallback never touched.
        assert_eq!((layouts(&tree, 0), layouts(&tree, 1)), (4, 0));
        laid_out(&mut element, &mut tree, 200.0);
        // Left: a fresh state. Chosen: laid out once.
        assert_eq!((layouts(&tree, 0), layouts(&tree, 1)), (0, 1));
        laid_out(&mut element, &mut tree, 200.0);
        // Staying on it keeps its state.
        assert_eq!(layouts(&tree, 1), 2);
        laid_out(&mut element, &mut tree, 400.0);
        assert_eq!(layouts(&tree, 1), 0);
    }

    #[test]
    fn first_fit_by_judges_rows_by_the_room_they_leave_the_probe() {
        let mut element = first_fit_by(
            Space::new().width(200.0).height(10.0).into(),
            vec![(
                Space::new().width(Length::Fill).height(10.0).into(),
                Box::new(|width: f32| width - 100.0) as Room<'_>,
            )],
            Space::new().width(Length::Fill).height(30.0).into(),
        );
        // Sized as the first candidate.
        assert_eq!(element.as_widget().size().width, Length::Fill);
        let mut tree = Tree::new(&element);
        // 350 leaves 250 for a 200 probe: the row fits.
        assert_eq!(
            laid_out(&mut element, &mut tree, 350.0).size(),
            Size::new(350.0, 10.0)
        );
        assert_eq!(FirstFit::<()>::chosen(&tree), 0);
        // 250 leaves 150: the last one.
        assert_eq!(
            laid_out(&mut element, &mut tree, 250.0).size(),
            Size::new(250.0, 30.0)
        );
        assert_eq!(FirstFit::<()>::chosen(&tree), 1);
    }
}
