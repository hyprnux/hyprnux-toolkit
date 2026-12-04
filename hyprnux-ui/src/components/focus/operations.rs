//! Tab navigation and the small widget operations that count, find, move and clear focus.

use super::*;

/// Which way a Tab press should move focus — [`navigation`]'s message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDirection {
    Next,
    Previous,
}

impl FocusDirection {
    /// Pure key-event -> direction mapping, factored out of [`navigation`]
    /// for unit testing (a `fn` pointer subscription filter can't easily be
    /// called directly in a test — this can).
    pub(super) fn from_shift(shift_held: bool) -> Self {
        if shift_held {
            Self::Previous
        } else {
            Self::Next
        }
    }

    /// The `Task` iced's own `focus_next`/`focus_previous` operations
    /// produce (`iced::widget::operation`) — hand this straight back from
    /// `update()`. Generic over the caller's own `Message`: the underlying
    /// operation never actually publishes one (`Outcome::None`, like every
    /// `Focusable` widget here — see [`Focusable::operate`]), so this
    /// compiles for any application's `Message` type with nothing to map.
    ///
    /// Then every scrollable holding the newly focused widget scrolls just
    /// enough to show it: on a page taller than its window, Tab
    /// never takes the ring off screen, with `theme.spacing().sm` around it.
    /// On both axes, so a horizontal strip (`gallery`) follows Tab too; with
    /// scrollables nested on one axis, the outer one is only approximated
    /// (see `ScrollToShow`).
    pub fn task<Message: Send + 'static>(self, theme: &HyprnuxTheme) -> iced::Task<Message> {
        let step = match self {
            Self::Next => iced::widget::operation::focus_next(),
            Self::Previous => iced::widget::operation::focus_previous(),
        };
        step.chain(scroll_focus_into_view(theme.spacing().sm))
    }
}

/// Subscribes to `Tab`/`Shift+Tab` and reports which way focus should move
/// — the one-line Tab-cycle wiring this crate's `Focusable` (and iced's own
/// `text_input`/`text_editor`/`combo_box`) all need, since iced 0.14 has no
/// built-in *application*-level Tab cycle, only the per-widget `Operation`
/// primitives `focus_next`/`focus_previous` this maps onto
/// ([`FocusDirection::task`]).
///
/// Wire it as:
/// ```ignore
/// fn subscription(&self) -> Subscription<Message> {
///     hyprnux_ui::components::focus::navigation().map(Message::FocusNav)
/// }
///
/// fn update(&mut self, message: Message) -> Task<Message> {
///     match message {
///         Message::FocusNav(direction) => direction.task(&self.theme),
///         // ...
///     }
/// }
/// ```
///
/// Only fires while the `Tab` press reached the application *un*captured
/// (`iced::event::Status::Ignored`) — not merely "no `text_editor` is on
/// screen": this is what keeps a *focused* `text_editor` free to insert a
/// literal tab character (it calls `shell.capture_event()` for every bound
/// key while focused, `Tab` included — confirmed against
/// `iced_widget-0.14.2/src/text_editor.rs`'s `Update::Binding` arm) instead
/// of losing focus to whatever's next, while an *unfocused* one (or no
/// `text_editor` at all) leaves `Tab` uncaptured and this fires normally.
pub fn navigation() -> iced::Subscription<FocusDirection> {
    iced::event::listen_with(|event, status, _window| {
        if status != iced::event::Status::Ignored {
            return None;
        }

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key::Key::Named(key::Named::Tab),
                modifiers,
                ..
            }) => Some(FocusDirection::from_shift(modifiers.shift())),
            _ => None,
        }
    })
}

/// A one-shot [`Operation`] that focuses the `target`-th focusable widget
/// encountered during traversal (0-indexed) and unfocuses every other one —
/// deterministic in a way that chaining `focus_next()` `target` times isn't
/// (nothing here depends on how many event-loop ticks a repeated `Task`
/// takes to apply, or on `Task::batch` ordering). The building block behind
/// the showcase's `--focus-index N` QA flag: "focus the Nth control and
/// show its ring" with no live keyboard input, wired at boot with
/// [`focus_index`].
pub(crate) struct FocusIndex {
    pub(super) target: usize,
    pub(super) current: usize,
}

impl FocusIndex {
    /// Focuses the `target`-th focusable widget of the subtree it runs on.
    pub(crate) fn new(target: usize) -> Self {
        Self { target, current: 0 }
    }
}

impl<T> Operation<T> for FocusIndex {
    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        if self.current == self.target {
            state.focus();
        } else {
            state.unfocus();
        }
        self.current += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
}

/// Moves focus to the next (`forward`) or previous focusable widget inside
/// `content`, wrapping at either end: iced's own `focus_next` unfocuses
/// past the last widget instead. The trap a modal layer (`side_sheet`,
/// `modal_overlay`'s dialog) keeps Tab in. Then the scrollables inside
/// `content` holding the new focus scroll just enough to show it with
/// `margin` around it, as [`FocusDirection::task`] does for the
/// page: a long sheet follows Tab, and nothing outside `content` moves.
pub(crate) fn cycle_focus<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &iced::Renderer,
    forward: bool,
    margin: f32,
) {
    let mut run = |op: Box<dyn Operation>| {
        let mut current = Some(op);
        while let Some(mut op) = current.take() {
            content
                .as_widget_mut()
                .operate(tree, layout, renderer, op.as_mut());
            if let widget::operation::Outcome::Chain(next) = op.finish() {
                current = Some(next);
            }
        }
    };
    let step = |forward: bool| -> Box<dyn Operation> {
        if forward {
            Box::new(widget::operation::focusable::focus_next())
        } else {
            Box::new(widget::operation::focusable::focus_previous())
        }
    };
    run(step(forward));
    // Past the end nothing holds focus any more: step onto the first/last.
    let counter = std::sync::Arc::new(std::sync::Mutex::new((0usize, false)));
    run(Box::new(FocusCounter(counter.clone())));
    let (total, any_focused) = *counter
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if total > 0 && !any_focused {
        run(step(forward));
    }
    scroll_to_focus(content, tree, layout, renderer, margin);
}

/// Where the focused widget of a subtree is: its id if it has one, and its
/// rank among the subtree's focusable widgets.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FocusSlot {
    pub(crate) id: Option<widget::Id>,
    pub(crate) index: usize,
}

/// Finds the [`FocusSlot`] of a subtree's focused widget.
#[derive(Default)]
pub(crate) struct FindFocusSlot {
    /// How many focusable widgets the subtree has, once it has run.
    pub(crate) count: usize,
    pub(crate) found: Option<FocusSlot>,
}

impl Operation for FindFocusSlot {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        if state.is_focused() && self.found.is_none() {
            self.found = Some(FocusSlot {
                id: id.cloned(),
                index: self.count,
            });
        }
        self.count += 1;
    }
}

/// Counts the focusable widgets of a subtree and whether one is focused
/// (`.0` total, `.1` any focused), through a shared cell (`Operation` must
/// be `Send`).
struct FocusCounter(std::sync::Arc<std::sync::Mutex<(usize, bool)>>);

impl Operation for FocusCounter {
    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        let mut counts = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        counts.0 += 1;
        counts.1 |= state.is_focused();
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Whether a focusable widget under the one it runs on has focus. Run on
/// one child to ask "is the focus in here" (`primitives::input`'s search
/// keys, `components::reflow_grid`'s arrows).
#[derive(Default)]
pub(crate) struct FocusProbe {
    pub(crate) focused: bool,
}

impl Operation for FocusProbe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        self.focused |= state.is_focused();
    }
}

/// Focuses the first focusable widget under the one it runs on, with its
/// keyboard ring, and unfocuses every other one there: `focus_index(0)`
/// scoped to one subtree.
#[derive(Default)]
pub(crate) struct FocusFirst {
    done: bool,
}

impl Operation for FocusFirst {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        if self.done {
            state.unfocus();
        } else {
            state.focus();
            self.done = true;
        }
    }
}

/// Reported through `Operation::custom`, with its own bounds, by a text
/// field that is not an iced `text_input` (which says so through
/// `Operation::text_input`), right before its `focusable`: the secret field.
/// It carries nothing of the field's content.
pub(crate) struct TextEntry;

/// Focuses the first text field under the one it runs on — an iced
/// `text_input`, or a field that reports [`TextEntry`] — and unfocuses every
/// other focusable widget there. A field announces itself, then reports its
/// `focusable` with the same bounds; an announcement whose `focusable` never
/// comes (hidden behind a modal) is dropped at the next one.
#[derive(Default)]
pub(crate) struct FocusFirstTextEntry {
    /// The bounds of the last field announced.
    announced: Option<Rectangle>,
    /// Whether a text field took the focus.
    pub(crate) found: bool,
}

impl Operation for FocusFirstTextEntry {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text_input(
        &mut self,
        _id: Option<&widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn widget::operation::TextInput,
    ) {
        self.announced = Some(bounds);
    }

    fn custom(
        &mut self,
        _id: Option<&widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if state.is::<TextEntry>() {
            self.announced = Some(bounds);
        }
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        let text_entry = self.announced.take() == Some(bounds);
        if text_entry && !self.found {
            state.focus();
            self.found = true;
        } else {
            state.unfocus();
        }
    }
}

/// An operation that sees every widget of a subtree but its focusables:
/// what a modal overlay lets reach the page behind an open dialog, and
/// what a `results_panel` lets reach its rows (none is a Tab stop).
pub(crate) struct HideFocusables<'a>(pub(crate) &'a mut dyn iced::advanced::widget::Operation);

impl iced::advanced::widget::Operation for HideFocusables<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        self.0
            .traverse(&mut |inner| operate(&mut HideFocusables(inner)));
    }

    fn container(&mut self, id: Option<&iced::widget::Id>, bounds: iced::Rectangle) {
        self.0.container(id, bounds);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        content_bounds: iced::Rectangle,
        translation: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.0
            .scrollable(id, bounds, content_bounds, translation, state);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: iced::Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
    }

    fn text_input(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.0.text_input(id, bounds, state);
    }

    // font-scan-allow: `Operation::text`, forwarded, not a text widget.
    fn text(&mut self, id: Option<&iced::widget::Id>, bounds: iced::Rectangle, text: &str) {
        // font-scan-allow: `Operation::text`, forwarded, not a text widget.
        self.0.text(id, bounds, text);
    }

    fn custom(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: iced::Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        self.0.custom(id, bounds, state);
    }
}

/// Unfocuses every focusable widget under the one it runs on.
pub(crate) struct UnfocusAll;

impl Operation for UnfocusAll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&widget::Id>,
        _bounds: Rectangle,
        state: &mut dyn FocusOperation,
    ) {
        state.unfocus();
    }
}

/// [`FocusIndex`] as a `Task` — see that type's doc. `target` counts only
/// [`Focusable`] widgets (and any other `operation::Focusable` widget, e.g.
/// a `text_input`) actually reachable in the current tree; an out-of-range
/// `target` simply unfocuses everything (the last `focusable` call's
/// `current != target` branch), same as iced's own `focus_previous` at the
/// start of a list.
pub fn focus_index<Message: Send + 'static>(target: usize) -> iced::Task<Message> {
    widget::operate(FocusIndex { target, current: 0 })
}
