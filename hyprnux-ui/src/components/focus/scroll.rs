//! Scrolling the focused widget, or a widget by id, into view.

use super::*;

/// Focuses the widget `id` names and scrolls every scrollable holding it
/// just enough to show it, `theme.spacing().sm` around it, like Tab does
/// ([`FocusDirection::task`]). For focus given back by the app: to the
/// thumbnail that opened a viewer (`gallery_thumbnail_id`), to a row after
/// its sheet closes.
pub fn focus_into_view<Message: Send + 'static>(
    id: impl Into<widget::Id>,
    theme: &HyprnuxTheme,
) -> iced::Task<Message> {
    iced::widget::operation::focus(id.into()).chain(scroll_focus_into_view(theme.spacing().sm))
}

/// Scrolls every scrollable holding the widget `id` names just enough to
/// show it, `theme.spacing().sm` around it, without moving the focus: an
/// inline form a list just opened, a row the app points to. It follows
/// the real ancestors of the widget, like Tab does ([`FocusDirection::task`]),
/// so a page and a strip inside it both move; nothing moves when it
/// already shows.
///
/// A widget operation only sees the tree as last laid out (the view built
/// after the `update` that returned this task). When the widget is not in
/// the tree, the task runs again, at most [`SCROLL_TO_SHOW_RELAUNCHES`]
/// times, then gives up: no polling and no timer, nothing after the widget
/// is found. Nothing promises a new layout between two runs, so a widget
/// that only appears later (after an animation, or measured at draw) is
/// not waited for.
pub fn scroll_to_show<Message: Send + 'static>(
    id: impl Into<widget::Id>,
    theme: &HyprnuxTheme,
) -> iced::Task<Message> {
    show_by_id(id.into(), theme.spacing().sm, SCROLL_TO_SHOW_RELAUNCHES)
}

/// How many times [`scroll_to_show`] runs again while its widget is not in
/// the laid-out tree.
pub const SCROLL_TO_SHOW_RELAUNCHES: usize = 2;

fn show_by_id<Message: Send + 'static>(
    id: widget::Id,
    margin: f32,
    left: usize,
) -> iced::Task<Message> {
    widget::operate(IdTarget::new(id.clone())).then(move |found: Option<Found>| {
        match next_step(found, left) {
            Step::Scroll(found) => widget::operate(ScrollToShow {
                scrollables: Scrollables::Holding(found.holders),
                target: found.target,
                margin,
            }),
            Step::Again(left) => show_by_id(id.clone(), margin, left),
            Step::Stop => iced::Task::none(),
        }
    })
}

/// What [`scroll_to_show`] does once it has looked for its widget.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Scroll(Found),
    /// Look again, with this many runs left after that one.
    Again(usize),
    Stop,
}

pub(super) fn next_step(found: Option<Found>, left: usize) -> Step {
    match (found, left) {
        (Some(found), _) => Step::Scroll(found),
        (None, 0) => Step::Stop,
        (None, left) => Step::Again(left - 1),
    }
}

/// Finds the bounds of the widget `id` names (whatever reports it: a
/// container, a focusable, a text input, a scrollable…) and every
/// scrollable on screen; [`Found`] keeps those holding it. Always answers,
/// `None` when the widget is not in the tree.
pub(crate) struct IdTarget {
    id: widget::Id,
    bounds: Option<Rectangle>,
    scrollables: Vec<(Rectangle, Rectangle)>,
}

impl IdTarget {
    pub(crate) fn new(id: widget::Id) -> Self {
        Self {
            id,
            bounds: None,
            scrollables: Vec::new(),
        }
    }

    pub(crate) fn found(&self) -> Option<Found> {
        self.bounds.map(|target| Found {
            target,
            holders: holders(target, &self.scrollables),
        })
    }

    fn see(&mut self, id: Option<&widget::Id>, bounds: Rectangle) {
        if self.bounds.is_none() && id == Some(&self.id) {
            self.bounds = Some(bounds);
        }
    }
}

impl Operation<Option<Found>> for IdTarget {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Found>>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&widget::Id>, bounds: Rectangle) {
        self.see(id, bounds);
    }

    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn FocusOperation,
    ) {
        self.see(id, bounds);
    }

    fn text_input(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn widget::operation::TextInput,
    ) {
        self.see(id, bounds);
    }

    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn widget::operation::Scrollable,
    ) {
        self.see(id, bounds);
        self.scrollables.push((bounds, content_bounds));
    }

    fn custom(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn std::any::Any,
    ) {
        self.see(id, bounds);
    }

    fn finish(&self) -> widget::operation::Outcome<Option<Found>> {
        widget::operation::Outcome::Some(self.found())
    }
}

/// Scrolls every scrollable holding the focused widget just enough to show
/// it, and does nothing when no widget has focus or it already shows.
pub(super) fn scroll_focus_into_view<Message: Send + 'static>(margin: f32) -> iced::Task<Message> {
    widget::operate(FocusedTarget::default()).then(move |found: Found| {
        widget::operate(ScrollToShow {
            scrollables: Scrollables::Holding(found.holders),
            target: found.target,
            margin,
        })
    })
}

/// The part of a scrollable's content on screen: from its offset, its
/// height.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    pub(crate) from: f32,
    pub(crate) length: f32,
}

/// The offset that shows an item `top`..`top + height` (in content
/// coordinates) with `margin` around it, moving as little as possible, or
/// `None` when it already shows.
pub(crate) fn offset_to_show(top: f32, height: f32, shown: Span, margin: f32) -> Option<f32> {
    let (start, end) = (top - margin, top + height + margin);
    if start < shown.from {
        Some(start.max(0.0))
    } else if end > shown.from + shown.length {
        Some((end - shown.length).max(0.0))
    } else {
        None
    }
}

/// Scrolls the scrollables inside `content` holding its focused widget
/// just enough to show it with `margin` around it, without a `Task`; does
/// nothing when nothing inside has focus.
pub(crate) fn scroll_to_focus<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    margin: f32,
) {
    let mut find = FocusedTarget::default();
    content.as_widget_mut().operate(
        tree,
        layout,
        renderer,
        &mut widget::operation::black_box(&mut find),
    );
    if let Some(found) = find.found() {
        content.as_widget_mut().operate(
            tree,
            layout,
            renderer,
            &mut ScrollToShow {
                scrollables: Scrollables::Holding(found.holders),
                target: found.target,
                margin,
            },
        );
    }
}

/// The focused widget and the scrollables holding it, as
/// [`FocusedTarget`] finds them.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub(crate) target: Rectangle,
    /// The bounds of every scrollable holding `target`.
    pub(crate) holders: Vec<Rectangle>,
}

/// Finds the focused widget's bounds and every scrollable on screen, then
/// which of those hold it ([`holders`]).
#[derive(Default)]
pub(crate) struct FocusedTarget {
    bounds: Option<Rectangle>,
    /// Each scrollable's bounds and content bounds.
    scrollables: Vec<(Rectangle, Rectangle)>,
}

impl FocusedTarget {
    pub(crate) fn found(&self) -> Option<Found> {
        self.bounds.map(|target| Found {
            target,
            holders: holders(target, &self.scrollables),
        })
    }
}

impl Operation<Found> for FocusedTarget {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Found>)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        if state.is_focused() {
            self.bounds = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn widget::operation::Scrollable,
    ) {
        self.scrollables.push((bounds, content_bounds));
    }

    fn finish(&self) -> widget::operation::Outcome<Found> {
        match self.found() {
            Some(found) => widget::operation::Outcome::Some(found),
            None => widget::operation::Outcome::None,
        }
    }
}

/// The bounds of the scrollables (`(bounds, content bounds)`) holding
/// `target`: those whose content holds it, then those whose content holds
/// one of these, and so on, so a page holds the strip that holds the
/// focused thumbnail even though, unscrolled, the thumbnail lies past the
/// page's own width. Layout bounds ignore scrolling, so a centre is enough
/// to tell; a scrollable next to the page holds neither.
pub(crate) fn holders(target: Rectangle, scrollables: &[(Rectangle, Rectangle)]) -> Vec<Rectangle> {
    let mut held = vec![false; scrollables.len()];
    let mut inner = vec![target.center()];
    loop {
        let mut grew = false;
        for (index, (bounds, content)) in scrollables.iter().enumerate() {
            if !held[index] && inner.iter().any(|&point| content.contains(point)) {
                held[index] = true;
                inner.push(bounds.center());
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    scrollables
        .iter()
        .zip(held)
        .filter_map(|(&(bounds, _), held)| held.then_some(bounds))
        .collect()
}

/// Which scrollables [`ScrollToShow`] moves.
pub(crate) enum Scrollables {
    /// The one with this id.
    Named(widget::Id),
    /// The ones with these bounds: [`Found::holders`].
    Holding(Vec<Rectangle>),
}

/// Scrolls just enough to show `target` with `margin` around it, each axis
/// on its own: a vertical page and a horizontal strip inside it both move.
/// With scrollables nested on one axis, the outer one is visited first and
/// measures the target where the inner one has not moved it yet; neither
/// the store nor Settings nests them.
pub(crate) struct ScrollToShow {
    pub(crate) scrollables: Scrollables,
    pub(crate) target: Rectangle,
    pub(crate) margin: f32,
}

impl<T> Operation<T> for ScrollToShow {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn widget::operation::Scrollable,
    ) {
        let concerned = match &self.scrollables {
            Scrollables::Named(only) => id == Some(only),
            Scrollables::Holding(holders) => holders.contains(&bounds),
        };
        if !concerned {
            return;
        }
        let x = offset_to_show(
            self.target.x - content_bounds.x,
            self.target.width,
            Span {
                from: translation.x,
                length: bounds.width,
            },
            self.margin,
        );
        let y = offset_to_show(
            self.target.y - content_bounds.y,
            self.target.height,
            Span {
                from: translation.y,
                length: bounds.height,
            },
            self.margin,
        );
        if x.is_some() || y.is_some() {
            state.scroll_to(iced::widget::scrollable::AbsoluteOffset { x, y });
        }
    }
}
