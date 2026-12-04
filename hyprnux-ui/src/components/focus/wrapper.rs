//! The [`Focusable`] wrapper: its focus state, how keys and presses move it, and the ring it draws.

use super::*;

/// Per-widget-tree focus bookkeeping behind [`Focusable`] — real
/// `widget::Tree` state, not caller state, the same choice
/// `primitives::stepped_slider`'s own `SteppedSliderState` makes (see that
/// module's doc) generalized to any wrapped child instead of one hand-drawn
/// canvas.
///
/// Two bits govern Tab traversal/the ring — see the `focus` module doc's
/// "Focus-visible" section for why a single `bool` can't represent both
/// "Tab/Shift+Tab should continue from here" and "draw the ring" — plus a
/// third, narrower one ([`Self::suppress_next_escape`]) for exactly one
/// control shape; see the `focus` module doc.
///
/// `pub(crate)`: reused as-is by [`Focusable::ring_around_child`]'s callers
/// (`primitives::selection`'s `radio_group`/`radio_group_horizontal`/
/// `segmented_control` — a group where the ring must surround whichever
/// *option* is selected, not the group's own outer bounds) sharing this
/// exact state/traversal/ring-drawing machinery through `Focusable` itself
/// rather than a second hand-rolled focus mechanism.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FocusState {
    /// Logical focus: gates `Enter`/`Space` activation, and is what
    /// [`operation::Focusable::is_focused`](iced::advanced::widget::operation::Focusable::is_focused)
    /// reports to iced's own `count`/`focus_next`/`focus_previous`
    /// operations to find "the current widget" and step from it. Set
    /// directly (never through [`FocusOperation::focus`]) by a mouse press
    /// landing on this widget, and through [`FocusOperation::focus`] by a
    /// keyboard-driven `focus_next`/`focus_previous`.
    pub(crate) focused: bool,
    /// Whether the ring should actually be drawn this frame — `true` only
    /// when `focused` was reached through [`FocusOperation::focus`] (a Tab/
    /// Shift+Tab step), never from a raw mouse-press field write. See the
    /// `focus` module doc.
    pub(crate) visible: bool,
    /// Armed for exactly one keyboard event by a
    /// `capture_activation` trigger's own `Activate` (see [`Focusable::
    /// capture_activation`]) — swallows a `Blur`-mapped `Escape` that
    /// immediately follows, instead of resetting this very `FocusState`,
    /// then clears itself either way. See the `focus` module doc and
    /// [`decide_key_action`] for the full reasoning; never set outside a
    /// `capture_activation` trigger, so an ordinary focusable control's
    /// Escape-blurs behavior is unaffected.
    pub(crate) suppress_next_escape: bool,
    /// The key whose press last ran [`Focusable::key_handler`] and
    /// published, while [`Focusable::key_release`] is set — that key coming
    /// back up publishes `key_release` once and clears this. Kept through
    /// focus changes (a click, `Escape`, Tab away), so a step still ends
    /// with its release the way a mouse drag does. Every stepping key is
    /// [`key::Named`], which keeps this `Copy`.
    pub(crate) pending_release: Option<key::Named>,
}

impl FocusOperation for FocusState {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
        self.visible = true;
        self.suppress_next_escape = false;
    }

    fn unfocus(&mut self) {
        self.focused = false;
        self.visible = false;
        self.suppress_next_escape = false;
    }
}

/// The key a published [`Focusable::key_handler`] step waits on for
/// its release — every stepping key is [`key::Named`]; anything else has no
/// release to wait for.
pub(super) fn step_release_key(pressed: &key::Key) -> Option<key::Named> {
    match pressed {
        key::Key::Named(named) => Some(*named),
        _ => None,
    }
}

/// Whether `released` coming up ends the pending keyboard step
/// ([`FocusState::pending_release`]).
pub(super) fn ends_pending_step(pending: Option<key::Named>, released: &key::Key) -> bool {
    matches!((pending, released), (Some(pending), key::Key::Named(named)) if pending == *named)
}

/// What an `Enter`/`Space`/`Escape` key press does while [`Focusable`] is
/// focused — a free, pure function (no `Message`, no widget tree) so the
/// key mapping itself is unit-testable without standing up a widget.
///
/// `pub(crate)`: reused by [`Focusable::ring_around_child`]'s own
/// `Escape`-blurs handling (`primitives::selection`'s `radio_group`/
/// `segmented_control`) — see [`FocusState`]'s doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyOutcome {
    /// `Enter`/`Space` — the native "this is a button" activation keys.
    Activate,
    /// `Escape` — loses focus (the `focus` module's "loses focus on Escape" rule).
    Blur,
    /// Any other key — [`Focusable`] has nothing to say about it; it falls
    /// through to whatever `content`'s own `update` already does with it.
    Ignore,
}

pub(crate) fn key_outcome(key: &key::Key) -> KeyOutcome {
    match key {
        key::Key::Named(key::Named::Enter | key::Named::Space) => KeyOutcome::Activate,
        key::Key::Named(key::Named::Escape) => KeyOutcome::Blur,
        _ => KeyOutcome::Ignore,
    }
}

/// [`key_outcome`], plus one more opt-in activation key: a trailing
/// `ArrowDown` — the native `<select>`/combobox convention ("Down opens the
/// menu") [`primitives::pick_list`](crate::primitives::pick_list)'s trigger and `components::
/// option_picker`'s own trigger both want, but a plain
/// `button`/`toggle` must never gain (`ArrowDown` on a focused button
/// should do nothing, not "activate" it) — hence a separate, opt-in
/// function rather than changing [`key_outcome`] itself. Only reached when
/// `key_outcome` itself already said `Ignore` — `Enter`/`Space`/`Escape`
/// keep their own meaning regardless of `activate_on_arrow_down`.
pub(super) fn key_outcome_for(key: &key::Key, activate_on_arrow_down: bool) -> KeyOutcome {
    match key_outcome(key) {
        KeyOutcome::Ignore
            if activate_on_arrow_down && matches!(key, key::Key::Named(key::Named::ArrowDown)) =>
        {
            KeyOutcome::Activate
        }
        outcome => outcome,
    }
}

/// What [`Focusable::update`] should actually *do* about a [`KeyOutcome`] —
/// the decision table for a keyboard event, factored out to a free, pure
/// function (no `Message`, no `Shell`, no widget tree) for the same reason
/// [`key_outcome`]/[`key_outcome_for`] are: unit-testable without standing
/// up a widget. See the `focus` module doc for the hazard it guards against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyAction {
    /// Something else already owns this key — `content_captured` was
    /// `true` (see [`decide_key_action`]'s own doc). Do nothing at all: no
    /// publish, no capture, no `FocusState` change.
    None,
    /// Publish `activate` (if any) and capture — [`KeyOutcome::Activate`]'s
    /// normal handling.
    Activate,
    /// Reset `FocusState` to default, capture, and redraw —
    /// [`KeyOutcome::Blur`]'s normal handling.
    Blur,
    /// A `Blur`-mapped `Escape` arrived while [`FocusState::
    /// suppress_next_escape`] was armed — capture it (so it doesn't leak
    /// further) without resetting `FocusState` at all. See this module's
    /// own phantom-`Escape` doc.
    SwallowEscape,
    /// [`KeyOutcome::Ignore`]'s normal handling — consult
    /// [`Focusable::key_handler`], if any.
    RunKeyHandler,
}

/// The pure decision `Focusable::update`'s `Event::Keyboard(KeyPressed { .. })`
/// arm reduces to, given:
/// - `outcome` — [`key_outcome_for`]'s own classification of the key;
/// - `content_captured` — `shell.is_event_captured()` read right after
///   `content.as_widget_mut().update(..)` already ran (see `Focusable::
///   update`'s own call order) — `content` itself already handled this key,
///   so [`Focusable`] must not *also* act on it. The check applies to all
///   three outcomes, not only [`KeyOutcome::Ignore`] (`primitives::slider`'s
///   own hover-gated arrow keys — see that variant's doc): a `content` that
///   captures `Enter`/`Space`/`Escape` for its own reasons must not be
///   double-acted-on by this widget's own Activate/Blur logic on top of it;
/// - `escape_swallow_armed` — [`FocusState::suppress_next_escape`]'s value
///   *before* this event (see `Focusable::update`'s own doc for why it's
///   read then unconditionally cleared, re-armed only by a fresh
///   `Activate` below) — a genuine `capture_activation` trigger's own
///   activation, immediately followed (same `Focusable`, next keyboard
///   event) by a `Blur`-mapped `Escape` that's actually a phantom re-
///   delivery of the very key that opened whatever this trigger just told
///   a sibling to open (this module's own phantom-`Escape` doc has the
///   full mechanism) — swallowed instead of blurring.
pub(crate) fn decide_key_action(
    outcome: KeyOutcome,
    content_captured: bool,
    escape_swallow_armed: bool,
) -> KeyAction {
    if content_captured {
        return KeyAction::None;
    }
    match outcome {
        KeyOutcome::Activate => KeyAction::Activate,
        KeyOutcome::Blur if escape_swallow_armed => KeyAction::SwallowEscape,
        KeyOutcome::Blur => KeyAction::Blur,
        KeyOutcome::Ignore => KeyAction::RunKeyHandler,
    }
}

/// Pure transition for a mouse/touch press landing on (or off) a
/// [`Focusable`] — factored out of `update` so the focus-visible bookkeeping
/// itself (the `focus` module doc) is unit-testable against plain [`FocusState`]
/// values. Returns `None` when nothing would actually change (so `update`
/// can skip an unnecessary `shell.request_redraw()`).
///
/// A press *on* the widget always focuses without ever showing the ring
/// (`visible: false`) — the focus-visible rule. A press elsewhere clears
/// focus if this widget currently holds it (click-elsewhere-unfocuses, the
/// same property `stepped_slider`'s own doc leans on: a container widget
/// dispatches a given event to every child regardless of which one
/// captures it, so this is reliably reached even when the press lands on,
/// and is captured by, some other widget entirely).
///
/// `pub(crate)` — reused by [`Focusable::ring_around_child`]'s own callers,
/// see [`FocusState`]'s doc. A press always clears
/// [`FocusState::suppress_next_escape`] too (both arms below build a fresh
/// `FocusState`/`FocusState::default()`) — a mouse takes over, so the
/// "phantom Escape right after a keyboard activation" window (this module's
/// own phantom-`Escape` doc) is over either way.
pub(crate) fn press_transition(current: FocusState, over_bounds: bool) -> Option<FocusState> {
    if over_bounds {
        if current.focused && !current.visible {
            None
        } else {
            Some(FocusState {
                focused: true,
                visible: false,
                suppress_next_escape: false,
                pending_release: None,
            })
        }
    } else if current.focused {
        Some(FocusState::default())
    } else {
        None
    }
}

/// Draws the keyboard-focus ring around `bounds` — the exact quad
/// [`Focusable::draw`] paints, factored out so [`Focusable::
/// ring_around_child`]'s own callers (`primitives::selection`'s
/// `radio_group`/`segmented_control`) can draw the identical ring around a
/// *different* rectangle (whichever option is currently selected, not the
/// group's own outer bounds — see [`FocusState`]'s doc) without a second
/// copy of this geometry. An outward inset from `bounds` (never a shrink),
/// same as `Focusable`'s own doc explains.
pub(crate) fn draw_ring<Renderer: renderer::Renderer>(
    renderer: &mut Renderer,
    bounds: Rectangle,
    radius: f32,
    color: Color,
    width: f32,
    gap: f32,
) {
    let inset = gap + width;
    let ring_bounds = Rectangle {
        x: bounds.x - inset,
        y: bounds.y - inset,
        width: bounds.width + inset * 2.0,
        height: bounds.height + inset * 2.0,
    };

    renderer.fill_quad(
        renderer::Quad {
            bounds: ring_bounds,
            border: Border {
                color,
                width,
                radius: (radius + inset).into(),
            },
            shadow: Shadow::default(),
            snap: true,
        },
        Background::Color(Color::TRANSPARENT),
    );
}

/// Wraps `content` so it participates in iced's keyboard-focus operations
/// — see the `focus` module doc. Builder-style, like [`super::super::Popover`]:
/// [`focusable`] covers the common case (an activation message, a corner
/// radius, the theme's own focus-ring tokens); reach for [`Focusable::new`]
/// directly for [`Focusable::id`] (targeting this exact instance with
/// [`iced::widget::operation::focus`]/`is_focused`, not just `focus_next`/
/// `focus_previous` traversal).
///
/// `activate: None` makes this a transparent passthrough: not focusable at
/// all (excluded from `focus_next`/`focus_previous` traversal — see
/// `operate`), no ring, no keyboard handling — the "disabled controls are
/// skipped by traversal" rule every caller in `primitives`/`components`
/// relies on (a disabled button/toggle/list row has no message to activate
/// with in the first place).
/// See the [`Focusable`] field of the same name (`key_handler`) — pulled
/// out to a named alias purely to keep clippy's `type_complexity` lint
/// quiet, not because it's reused anywhere else.
type KeyHandler<'a, Message> = Box<dyn Fn(&key::Key) -> Option<Message> + 'a>;

/// Which rectangle [`Focusable::draw`] rings — see [`Focusable::
/// ring_around_child`]'s own doc. `Bounds` (the default from
/// [`Focusable::new`]) is the ordinary case: the ring surrounds
/// `content`'s own outer bounds, exactly `layout.bounds()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RingTarget {
    Bounds,
    /// Ring `layout.children().nth(_)` instead — a *group* whose `content`
    /// lays its options out as direct children in order (`primitives::
    /// selection`'s `radio_group`/`segmented_control`) and wants the ring on
    /// whichever one is currently selected, not the group's own outer
    /// bounds. No ring at all if the index is out of range for the current
    /// layout (an `if let Some(target) = …` in `draw` — never falls back to
    /// `Bounds`).
    Child(usize),
}

pub struct Focusable<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    activate: Option<Message>,
    /// Makes this focusable/ring-drawn even with `activate: None` — for a
    /// trigger whose keyboard "activation" is observed by a *sibling*
    /// widget (via `shell.is_event_captured()`) rather than published as
    /// this widget's own `Message` — [`primitives::pick_list`]'s trigger,
    /// whose real open/close state lives inside `components::Popover`'s own
    /// hidden tree state. See [`focusable_trigger`].
    ///
    /// [`primitives::pick_list`]: crate::primitives::pick_list
    capture_activation: bool,
    /// Also treats a trailing `ArrowDown` as an activation key, alongside
    /// `Enter`/`Space` — see [`key_outcome_for`]'s doc. Opt-in so an
    /// ordinary `button`/`toggle` never gains it.
    activate_on_arrow_down: bool,
    /// Consulted for a key [`key_outcome_for`] itself calls `Ignore` while
    /// this widget is focused — `primitives::slider`'s own ←/→/↑/↓/Home/End
    /// stepping, the one control here whose "activation" is a
    /// *range* of possible messages (one per key), not a single fixed one
    /// `on_activate`/`on_activate_maybe` can hold. `None` for every other
    /// caller, unaffected.
    key_handler: Option<KeyHandler<'a, Message>>,
    /// Published when the key whose press [`Self::key_handler`] just
    /// answered comes back up (see [`FocusState::pending_release`]) — a
    /// keyboard step is one press-to-release gesture, like a mouse drag, so
    /// `primitives::slider`/`stepped_slider` pass their `on_release` here.
    /// Auto-repeat presses keep stepping and release once, at the end.
    key_release: Option<Message>,
    id: Option<widget::Id>,
    radius: f32,
    ring_color: Color,
    ring_width: f32,
    ring_gap: f32,
    /// See [`RingTarget`]/[`Focusable::ring_around_child`]. `Bounds` for
    /// every caller except [`Focusable::ring_around_child`]'s own users.
    ring_target: RingTarget,
}

impl<'a, Message: Clone + 'a> Focusable<'a, Message> {
    /// `radius` should match `content`'s own rendered corner radius (e.g.
    /// `theme.radii_for(SurfaceLevel::Regular)` for `primitives::button`,
    /// `theme.radii().pill` for a pill-shaped toggle) so the ring reads as
    /// an outline of the same shape, not a mismatched rounded-vs-square
    /// box. Ring color/width come from `theme.colors().border_focus` and a
    /// fixed 2px — the same token `text_field`'s own `Status::Focused`
    /// border uses (`HyprnuxTheme::input_style`) — captured once here
    /// rather than read from `draw`'s own generic `theme: &Theme`
    /// parameter, the same "capture from `HyprnuxTheme` at construction"
    /// choice `stepped_slider`'s `SteppedSliderProgram` documents.
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        radius: f32,
        theme: &HyprnuxTheme,
    ) -> Self {
        Self {
            content: content.into(),
            activate: None,
            capture_activation: false,
            activate_on_arrow_down: false,
            key_handler: None,
            key_release: None,
            id: None,
            radius,
            ring_color: theme.colors().border_focus,
            ring_width: 2.0,
            ring_gap: 2.0,
            ring_target: RingTarget::Bounds,
        }
    }

    /// The message [`Focusable`] publishes when focused and `Enter`/`Space`
    /// is pressed. Leaving this `None` (the default from [`Focusable::new`])
    /// is what makes the whole wrapper a no-op passthrough — see the type's
    /// own doc.
    pub fn on_activate(mut self, message: Message) -> Self {
        self.activate = Some(message);
        self
    }

    /// [`Focusable::on_activate`] from an `Option` directly — the
    /// `on_press`/`on_toggle_maybe` convention this crate already uses for
    /// "no message at all disables the control", so a caller (e.g.
    /// `primitives::switch`, whose own `on_toggle` is already an `Option`)
    /// doesn't need an `if let`/`match` just to thread it through.
    pub fn on_activate_maybe(mut self, message: Option<Message>) -> Self {
        self.activate = message;
        self
    }

    /// Assigns this instance a stable [`iced::advanced::widget::Id`], so a
    /// caller can target it directly with
    /// `iced::widget::operation::focus`/`is_focused` rather than only
    /// stepping through it via `focus_next`/`focus_previous` traversal.
    /// Not needed for Tab-cycling itself — traversal order comes from
    /// layout position, not from having an `Id` at all.
    pub fn id(mut self, id: impl Into<widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Overrides the ring color/width [`Focusable::new`] otherwise took
    /// from `theme.colors().border_focus` at 2px — for a caller whose child
    /// needs a different ring for contrast reasons (none in this crate
    /// today; provided for completeness, the same way `stepped_slider`
    /// hardcodes its own ring rather than exposing one).
    pub fn ring(mut self, color: Color, width: f32) -> Self {
        self.ring_color = color;
        self.ring_width = width;
        self
    }

    /// See the [`Self::capture_activation`] field's own doc — crate-internal,
    /// used only by [`focusable_trigger`].
    pub(crate) fn capture_activation(mut self, enabled: bool) -> Self {
        self.capture_activation = enabled;
        self
    }

    /// See the [`Self::activate_on_arrow_down`] field's own doc.
    pub(crate) fn activate_on_arrow_down(mut self, enabled: bool) -> Self {
        self.activate_on_arrow_down = enabled;
        self
    }

    /// See the [`Self::key_handler`] field's own doc — `primitives::slider`'s
    /// own arrow/Home/End stepping.
    pub(crate) fn on_key(mut self, handler: impl Fn(&key::Key) -> Option<Message> + 'a) -> Self {
        self.key_handler = Some(Box::new(handler));
        self
    }

    /// See the [`Self::key_release`] field's own doc. `None` is no release
    /// message, the same as never calling this.
    pub(crate) fn on_key_release(mut self, message: Option<Message>) -> Self {
        self.key_release = message;
        self
    }

    /// Rings `layout.children().nth(index)` instead of `content`'s own
    /// outer bounds — what lets `primitives::selection`'s `radio_group`/
    /// `radio_group_horizontal`/`segmented_control` build directly on
    /// [`Focusable`] instead of a second, hand-rolled `Widget` impl: those
    /// controls are one Tab stop for a whole
    /// *group* of already-laid-out options (`content` is the `row!`/
    /// `column!` of them), and the ring must surround whichever option
    /// `index` names — normally the currently-selected one, recomputed on
    /// every `view()` call as `content` itself is — not the group's own
    /// outer bounds [`Focusable`] rings by default. Combine with
    /// [`Focusable::on_key`] for the arrow-key stepping (the group has no
    /// `Enter`/`Space` activation of its own — arrowing *is* the
    /// selection). See [`RingTarget::Child`]'s own doc for what happens
    /// when `index` is out of range.
    pub(crate) fn ring_around_child(mut self, index: usize) -> Self {
        self.ring_target = RingTarget::Child(index);
        self
    }
}

impl<Message, Theme, Renderer> Focusable<'_, Message, Theme, Renderer> {
    /// Whether this instance participates in Tab traversal/the ring at all
    /// — `true` for a real activation message, a capture-only trigger, or a
    /// per-key handler; `false` (the default, `Focusable::new` alone) is
    /// the transparent-passthrough "disabled control" case this type's own
    /// doc describes. No `Message: Clone` bound needed (unlike the builders
    /// above), so this lives in its own `impl` block, shared by the `Widget`
    /// impl below.
    fn is_focus_target(&self) -> bool {
        self.activate.is_some() || self.capture_activation || self.key_handler.is_some()
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Focusable<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Renderer: renderer::Renderer,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<FocusState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(FocusState::default())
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
        renderer: &Renderer,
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
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);

        // Not activatable at all -> not focusable at all: excluded from
        // `focus_next`/`focus_previous` traversal entirely, rather than
        // present-but-never-activatable. See the type's own doc.
        if self.is_focus_target() {
            let state = tree.state.downcast_mut::<FocusState>();
            operation.focusable(self.id.as_ref(), layout.bounds(), state);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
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

        if !self.is_focus_target() {
            return;
        }

        let state = tree.state.downcast_mut::<FocusState>();

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let over_bounds = cursor.position_over(layout.bounds()).is_some();
                if let Some(next) = press_transition(*state, over_bounds) {
                    *state = FocusState {
                        pending_release: state.pending_release,
                        ..next
                    };
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, .. })
                if ends_pending_step(state.pending_release, key) =>
            {
                state.pending_release = None;
                if let Some(message) = self.key_release.clone() {
                    shell.publish(message);
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if state.focused => {
                let outcome = key_outcome_for(key, self.activate_on_arrow_down);
                // Consumed by `decide_key_action` below; cleared
                // unconditionally right after — armed again
                // only by a genuine `capture_activation` `Activate` in the
                // `KeyAction::Activate` arm. See `FocusState::
                // suppress_next_escape`'s own doc.
                let was_armed = state.suppress_next_escape;
                state.suppress_next_escape = false;

                match decide_key_action(outcome, shell.is_event_captured(), was_armed) {
                    KeyAction::None => {}
                    KeyAction::Activate => {
                        // `capture_activation`-only triggers (no real
                        // `activate` message — see that field's doc) still
                        // capture the event so a sibling widget (`Popover`)
                        // can observe the activation via
                        // `shell.is_event_captured()`.
                        if let Some(activate) = self.activate.clone() {
                            shell.publish(activate);
                        }
                        shell.capture_event();
                        state.suppress_next_escape = self.capture_activation;
                    }
                    KeyAction::Blur => {
                        *state = FocusState {
                            pending_release: state.pending_release,
                            ..FocusState::default()
                        };
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    KeyAction::SwallowEscape => {
                        // A phantom `Escape` right after this
                        // trigger's own capture-only `Activate` — captured
                        // so it doesn't leak further, but `FocusState` is
                        // left untouched (no redraw needed either).
                        shell.capture_event();
                    }
                    KeyAction::RunKeyHandler => {
                        if let Some(handler) = &self.key_handler {
                            if let Some(message) = handler(key) {
                                shell.publish(message);
                                shell.capture_event();
                                if self.key_release.is_some() {
                                    state.pending_release = step_release_key(key);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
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

        if !self.is_focus_target() {
            return;
        }

        let state = tree.state.downcast_ref::<FocusState>();
        if !state.visible {
            return;
        }

        // Drawn *outside* the ringed rectangle's own bounds (an outward
        // inset, never a shrink) so the ring never affects this widget's
        // own layout size — `layout()` above returns exactly `content`'s
        // own node, with no extra padding reserved for it, regardless of
        // `ring_target`.
        let ring_bounds = match self.ring_target {
            RingTarget::Bounds => Some(layout.bounds()),
            RingTarget::Child(index) => layout.children().nth(index).map(|child| child.bounds()),
        };
        if let Some(ring_bounds) = ring_bounds {
            draw_ring(
                renderer,
                ring_bounds,
                self.radius,
                self.ring_color,
                self.ring_width,
                self.ring_gap,
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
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
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Focusable<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(focusable: Focusable<'a, Message, Theme, Renderer>) -> Self {
        Element::new(focusable)
    }
}

/// [`Focusable::new`] + [`Focusable::on_activate_maybe`] in one call — what
/// every `primitives`/`components` call site in this crate uses (`button`,
/// `toggle`/`switch`, `list_row_pressable`): wrap `content`, publish
/// `activate` on `Enter`/`Space` while focused, `None` for "not focusable,
/// renders exactly as if unwrapped" (a disabled control). `radius` should
/// match `content`'s own corner radius — see [`Focusable::new`]'s doc.
pub fn focusable<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    activate: Option<Message>,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Focusable::new(content, radius, theme)
        .on_activate_maybe(activate)
        .into()
}

/// A trigger whose keyboard "activation" (`Enter`/`Space`/a trailing
/// `ArrowDown`) has no `Message` of its own to publish — combines
/// [`Focusable::new`], [`Focusable::capture_activation`] and
/// [`Focusable::activate_on_arrow_down`] in one call, `pub(crate)` since
/// it's not a general-purpose building block the way [`focusable`] is.
///
/// [`primitives::pick_list`]'s trigger is the one caller: its real open/
/// close state lives entirely inside `components::Popover`'s own hidden
/// `widget::Tree` state (the uncontrolled convenience `pick_list` deliberately
/// keeps — see that function's own doc), so there is no `Message` this
/// wrapper could publish that would mean "open the menu". Instead, `Popover`
/// itself watches for this exact shape from its own `update()` — an anchor
/// that just captured a keyboard activation event while `PopoverTrigger::
/// Click` — and opens from that, via `shell.is_event_captured()` (see
/// `components::popover`'s own doc). Still Tab-reachable and ring-drawn,
/// exactly like [`focusable`] — only the *publish* half is skipped.
///
/// [`primitives::pick_list`]: crate::primitives::pick_list
pub(crate) fn focusable_trigger<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Focusable::new(content, radius, theme)
        .capture_activation(true)
        .activate_on_arrow_down(true)
        .into()
}
