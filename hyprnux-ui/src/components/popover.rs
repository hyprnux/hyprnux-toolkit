//! `Popover` — a generic, reusable "hover-anchored interactive overlay"
//! primitive: an `anchor` element that, once hovered, floats `content`
//! below it via iced's real overlay system, so it can paint over whatever
//! sibling content sits underneath the anchor's own container. This is the
//! same mechanism `iced_widget::tooltip`/`pick_list` use internally,
//! generalized here to arbitrary *interactive* content rather than a plain
//! hover caption or a fixed option list — built for `ChromeStyle::Menu`'s
//! dropdown (`components::window_chrome::menu_cluster_inner`), but
//! intentionally domain-free: any anchor that wants a "hover reveals a
//! floating panel, closes on leave or Escape" interaction can reuse this
//! instead of a bespoke overlay `Widget` impl (see
//! `feedback_shared_ui_components` in project memory — missing UI
//! mechanisms belong here as generic primitives, not one-off code).
//!
//! `Popover` draws nothing of its own — `content` arrives already styled
//! by the caller (see `window_chrome::menu_panel`, which wraps its rows in
//! a `Thick`/`Raised` glass card before handing them to [`Popover::new`]).
//! That is also why, unlike [`super::tooltip::tooltip`], this module has no
//! free `popover(...)` helper function: there is no default visual chrome
//! to bake into one.
//!
//! Three differences from `iced_widget::tooltip::Tooltip` (the closest
//! built-in analog), all necessary for a *clickable* floating panel:
//! 1. `content` is fully interactive — every event reaching the overlay is
//!    forwarded into it (`update`/`mouse_interaction`/`operate`). Tooltip's
//!    own overlay never overrides `update` at all, so nothing inside a
//!    tooltip can ever be pressed.
//! 2. It stays open while the pointer is over *either* the anchor or the
//!    floating content. Tooltip only ever tracks its own `content` (i.e.
//!    this widget's anchor) bounds, so moving the pointer into the tip
//!    itself immediately closes it — fine for a caption, not for a menu.
//! 3. `Escape` force-closes it. An overlay's `update` runs regardless of
//!    where the cursor is, so this needs no extra plumbing.

use std::rc::Rc;

use iced::advanced::widget::{self, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard;
use iced::window;
use iced::{Element, Event, Length, Rectangle, Size, Vector};

/// Which edge of `content` aligns with the corresponding edge of the
/// anchor. `End` (content's trailing edge flush with the anchor's trailing
/// edge) is what a top-right badge wants ("anchored under the badge");
/// `Start` is available for a leading-aligned anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopoverAlign {
    Start,
    #[default]
    End,
}

/// How a [`Popover`] opens/closes — see [`Popover::trigger`]. Every mode
/// shares the same overlay-positioning and `Escape`-closes mechanics; only
/// the open condition and the "should this close now" check differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopoverTrigger {
    /// Opens while the pointer is over the anchor; closes once the pointer
    /// leaves both the anchor and the floating content. Right for a
    /// caption-style reveal (`ChromeStyle::Menu`'s handle badge).
    #[default]
    Hover,
    /// Opens/closes on a left click or tap on the anchor (a toggle), and
    /// closes on an outside press or as soon as `content`'s own `update`
    /// captures an *activation* event — a pointer/touch press or release,
    /// or a keyboard `Enter`/`Space` (see the free fn `is_activation_event`
    /// in this module) — the conventional shape for a menu/dropdown
    /// button. `components::menu_button` is built on this. Only an
    /// activation event closes it this way: a captured `WheelScrolled`
    /// (a long menu list scrolling itself — see `menu_button::MenuList::
    /// update`'s own wheel-scroll arm, which captures the event too, so
    /// the scroll doesn't fall through to whatever's behind the open
    /// panel) or any other captured event never does, so scrolling a long
    /// `pick_list`/`menu_button` menu with the mouse wheel never closes it;
    /// only a genuine row selection does.
    ///
    /// A caller whose `content` captures presses/keys for reasons that
    /// have nothing to do with activating a row at all — e.g.
    /// `components::option_picker`'s own search field, which captures
    /// every press/typed key it receives — should use [`Popover::open`]'s
    /// controlled mode instead: there, content capturing an event never
    /// auto-closes the panel, full stop; the caller alone decides when to
    /// close.
    Click,
    /// Opens and closes only as the caller says ([`Popover::open`]'s
    /// controlled mode): a press on the anchor goes to the anchor alone and
    /// never toggles the panel, so a search field keeps its own press and
    /// focus while its results float under it. An outside press (neither
    /// the anchor nor the panel) or `Escape` asks to close, as in
    /// [`Self::Click`].
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Closed,
    Open,
}

/// See the module doc. Renders `anchor` in place (reporting exactly
/// `anchor`'s own size to its parent, same as `Tooltip`) and, once open,
/// floats `content` below it as a real overlay.
pub struct Popover<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    anchor: Element<'a, Message, Theme, Renderer>,
    content: Element<'a, Message, Theme, Renderer>,
    align: PopoverAlign,
    gap: f32,
    trigger: PopoverTrigger,
    force_open: bool,
    match_anchor_width: bool,
    flip_when_no_room: bool,
    /// See [`Popover::open_on_trigger_key`].
    open_on_trigger_key: bool,
    /// See [`Popover::open`]. `None` (the default) is the
    /// "uncontrolled" mode — everything else on this type applies in both
    /// modes.
    controlled: Option<Controlled<'a, Message>>,
}

/// A [`Popover::open`] caller's own open/closed flag plus the message
/// constructor this widget publishes through instead of mutating its own
/// state directly — see that method's doc. `Rc`, not a bare closure,
/// because the same constructor is needed in both `Popover::update` (the
/// anchor's own toggle/hover-open) and `PopoverOverlay` (every close
/// condition) without requiring `Fn(bool) -> Message` itself to be
/// `Clone`.
struct Controlled<'a, Message> {
    is_open: bool,
    on_open_change: Rc<dyn Fn(bool) -> Message + 'a>,
}

impl<'a, Message, Theme, Renderer> Popover<'a, Message, Theme, Renderer> {
    pub fn new(
        anchor: impl Into<Element<'a, Message, Theme, Renderer>>,
        content: impl Into<Element<'a, Message, Theme, Renderer>>,
    ) -> Self {
        Self {
            anchor: anchor.into(),
            content: content.into(),
            align: PopoverAlign::default(),
            gap: 0.0,
            trigger: PopoverTrigger::default(),
            force_open: false,
            match_anchor_width: false,
            flip_when_no_room: false,
            open_on_trigger_key: false,
            controlled: None,
        }
    }

    /// Which edge `content` aligns to — see [`PopoverAlign`]. Default `End`.
    pub fn align(mut self, align: PopoverAlign) -> Self {
        self.align = align;
        self
    }

    /// Vertical gap (px) between the anchor's bottom edge and `content`'s
    /// top edge. Default `0.0`.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// How this popover opens/closes — see [`PopoverTrigger`]. Default
    /// `Hover`.
    pub fn trigger(mut self, trigger: PopoverTrigger) -> Self {
        self.trigger = trigger;
        self
    }

    /// Starts this popover already open, bypassing its normal
    /// hover/click trigger — e.g. a menu that should be open the moment it
    /// mounts, or a deterministic QA scenario that needs an overlay visible
    /// without a live pointer (`showcase`'s `--open-menu`). Only the
    /// *initial* widget state is affected (`Widget::state()`, read once
    /// when this popover's `widget::Tree` is first built) — the normal
    /// close conditions (`Escape`, an outside press, a `Click`-mode
    /// selection) still apply after that, exactly as if the user had
    /// opened it themselves. Default `false`.
    pub fn force_open(mut self, force_open: bool) -> Self {
        self.force_open = force_open;
        self
    }

    /// Pins `content`'s rendered width to exactly the anchor's own measured
    /// width (`layout.bounds().width`, known once `overlay()` runs — see
    /// `PopoverOverlay::layout`) instead of letting it size to its own
    /// intrinsic content, the same way `iced_widget::pick_list`'s built-in
    /// overlay calls `.width(bounds.width)` on its `Menu` (verified against
    /// `iced_widget-0.14.2/src/pick_list.rs`). `primitives::pick_list` is
    /// the first caller — a select's dropdown reading narrower or (for a
    /// short option) *shorter* than its own trigger looks broken. Pinning
    /// to an exact match rather than a true minimum (which would still let
    /// a very long option grow the panel wider) is a deliberate
    /// simplification: nothing in this crate's primitives has access to a
    /// `Renderer`/font system outside of `Widget::layout()` to measure an
    /// option label's real width up front the way `PickList::layout` does
    /// (it precomputes `labels_width` from every option's `Paragraph::
    /// min_width()`); a caller with unusually long option labels should
    /// widen its own trigger instead. Default `false` — every existing
    /// `Popover` caller (`menu_button`, `window_chrome`'s cluster popovers)
    /// keeps sizing `content` to its own intrinsic size, unaffected.
    pub fn match_anchor_width(mut self, match_anchor_width: bool) -> Self {
        self.match_anchor_width = match_anchor_width;
        self
    }

    /// Flips `content` to open **above** the anchor instead of below it when
    /// there isn't enough room below within the overlay's own bounds (the
    /// window, in practice) — a select or menu anchored near the bottom of a
    /// long scrollable page shouldn't render its panel half off-screen.
    /// Default `false`, so existing callers keep today's always-below
    /// placement exactly. When enabled, the check is a simple "does
    /// `content`'s measured height fit between the anchor's bottom edge and
    /// the overlay's own bottom edge" — no attempt to also re-check room
    /// *above* before flipping (a panel taller than the entire overlay
    /// clips at whichever edge it opens from either way, below or above).
    pub fn flip_when_no_room(mut self, flip_when_no_room: bool) -> Self {
        self.flip_when_no_room = flip_when_no_room;
        self
    }

    /// Puts this [`Popover`] in **controlled** mode: the caller owns
    /// `is_open` in its own model instead of this widget tracking an
    /// open/closed flag internally — the same "state lives in the
    /// caller" shape `components::option_picker` already uses for
    /// everything else about itself (search text, expansion, highlight).
    /// `on_open_change` is this widget's only way to ask for a change: an
    /// anchor press (`Click`) publishes `on_open_change(!is_open)`; an
    /// anchor hover while closed (`Hover`) publishes
    /// `on_open_change(true)`; an outside press or `Escape` publishes
    /// `on_open_change(false)` — see [`PopoverTrigger`]'s own doc for
    /// which open condition applies per mode. Two things change from the
    /// default (uncontrolled) mode:
    ///
    /// 1. `content` capturing an event **never** auto-closes the panel —
    ///    not even for the activation events uncontrolled `Click` mode
    ///    reacts to (see that variant's doc). A controlled caller decides
    ///    for itself when to close instead (e.g.
    ///    `components::option_picker::update`'s own `Pick` handling,
    ///    which closes by setting its own `is_open` to `false`). This is
    ///    what lets `option_picker`'s search field capture presses and
    ///    typed keys, and its row list capture wheel scrolls and
    ///    collapsible-group-header clicks, without ever closing the panel
    ///    by accident.
    /// 2. This widget's internal `State` (`Widget::state`/`tree`) is
    ///    overwritten to mirror `is_open` on every rebuild (`Widget::
    ///    diff`, called on every `view()`), so it can never drift from
    ///    the caller's own value.
    ///
    /// [`Popover::force_open`] still works layered under this (it also
    /// forces the *initial* `State::Open` — see that method's doc), but a
    /// controlled caller has no real reason to combine the two: setting
    /// its own initial `is_open: true` already opens it through the
    /// normal controlled path.
    pub fn open(mut self, is_open: bool, on_open_change: impl Fn(bool) -> Message + 'a) -> Self {
        self.controlled = Some(Controlled {
            is_open,
            on_open_change: Rc::new(on_open_change),
        });
        self
    }

    /// Controlled `Click` mode only (see [`Popover::open`]): while closed,
    /// an anchor that captures `Enter`, `Space` or `ArrowDown` — a
    /// `focusable_trigger` such as `primitives::menu_trigger`, or a button —
    /// publishes `on_open_change(true)`, the keyboard twin of the anchor
    /// press. Off by default: a controlled caller whose trigger already
    /// publishes its own open message (`components::option_picker`) would
    /// open twice.
    pub fn open_on_trigger_key(mut self, enabled: bool) -> Self {
        self.open_on_trigger_key = enabled;
        self
    }
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Popover<'a, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn children(&self) -> Vec<widget::Tree> {
        vec![
            widget::Tree::new(&self.anchor),
            widget::Tree::new(&self.content),
        ]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.diff_children(&[self.anchor.as_widget(), self.content.as_widget()]);
        // Controlled mode: the caller's `is_open` is the single source of
        // truth, resynced into this widget's own internal `State` on
        // every rebuild — see `Popover::open`'s doc, point 2. Uncontrolled
        // `Popover`s (`controlled: None`) are left untouched here: their
        // `State` only ever changes from inside `update`/`PopoverOverlay::
        // update`.
        if let Some(controlled) = &self.controlled {
            let state = tree.state.downcast_mut::<State>();
            *state = if controlled.is_open || self.force_open {
                State::Open
            } else {
                State::Closed
            };
        }
    }

    fn state(&self) -> widget::tree::State {
        let is_open = self.force_open
            || self
                .controlled
                .as_ref()
                .is_some_and(|controlled| controlled.is_open);
        let initial = if is_open {
            State::Open
        } else {
            State::default()
        };
        widget::tree::State::new(initial)
    }

    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn size(&self) -> Size<Length> {
        self.anchor.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.anchor.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.anchor
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Opening is decided here (hover/press over the anchor's own
        // layout bounds, the only bounds this widget itself knows about);
        // closing is decided entirely by the `Overlay` below, which also
        // knows the floating panel's own bounds — see the module doc's
        // point 2 and [`PopoverTrigger`]'s own doc for the two modes.
        match self.trigger {
            PopoverTrigger::Hover => {
                if matches!(
                    event,
                    Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_))
                ) {
                    let is_closed = match &self.controlled {
                        Some(controlled) => !controlled.is_open,
                        None => *tree.state.downcast_ref::<State>() == State::Closed,
                    };
                    if is_closed && cursor.is_over(layout.bounds()) {
                        match &self.controlled {
                            Some(controlled) => shell.publish((controlled.on_open_change)(true)),
                            None => {
                                let state = tree.state.downcast_mut::<State>();
                                *state = State::Open;
                                shell.invalidate_layout();
                                shell.request_redraw();
                            }
                        }
                    }
                }
            }
            PopoverTrigger::Click => {
                let is_press = matches!(
                    event,
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                        | Event::Touch(iced::touch::Event::FingerPressed { .. })
                );
                if is_press && cursor.is_over(layout.bounds()) {
                    match &self.controlled {
                        Some(controlled) => {
                            shell.publish((controlled.on_open_change)(!controlled.is_open));
                        }
                        None => {
                            let state = tree.state.downcast_mut::<State>();
                            *state = match *state {
                                State::Closed => State::Open,
                                State::Open => State::Closed,
                            };
                            shell.invalidate_layout();
                            shell.request_redraw();
                        }
                    }
                    shell.capture_event();
                }
            }
            PopoverTrigger::Manual => {}
        }

        self.anchor.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        // Keyboard-activation open: `Click` mode's anchor is
        // `primitives::form_controls::focusable_trigger`-wrapped
        // (`components::focus::Focusable::capture_activation`) for
        // `primitives::pick_list` — it has no `Message` of its own to
        // publish on `Enter`/`Space`/`ArrowDown`, so it just captures the
        // event while focused instead (see that function's own doc). This
        // is where `Popover` notices that capture and opens from it — the
        // anchor's own keyboard focus (Tab-reached, drawn by its own ring)
        // is never touched by this widget, so `Escape` closing the panel
        // again leaves focus sitting right back on the trigger, no extra
        // wiring needed *in the common case*. A batched `Enter` + `Escape`
        // (both reaching the still-closed-at-batch-start base tree in the
        // same `UserInterface::update` call — see `components::focus`'s own
        // doc) would also reach this trigger's `Focusable::update` and blur
        // it from under the panel it just told this widget to open;
        // `FocusState::suppress_next_escape` closes that gap on the
        // `Focusable` side, so nothing is needed here. Scoped to uncontrolled mode only
        // (`self.controlled: None`): a controlled caller (`components::
        // option_picker`) wires its own trigger activation straight to
        // `OpenChanged` already, so this would only double-publish there.
        if let Some(controlled) = &self.controlled {
            if self.open_on_trigger_key
                && self.trigger == PopoverTrigger::Click
                && !controlled.is_open
                && shell.is_event_captured()
                && is_open_key(event)
            {
                shell.publish((controlled.on_open_change)(true));
            }
        } else if self.trigger == PopoverTrigger::Click
            && shell.is_event_captured()
            && is_open_key(event)
        {
            let state = tree.state.downcast_mut::<State>();
            if *state == State::Closed {
                *state = State::Open;
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.anchor.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.anchor.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: layout::Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.anchor
                .as_widget_mut()
                .operate(&mut tree.children[0], layout, renderer, operation);
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut widget::Tree,
        layout: layout::Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        let mut children = tree.children.iter_mut();
        let anchor_tree = children
            .next()
            .expect("Popover::children always allocates an anchor tree");
        let content_tree = children
            .next()
            .expect("Popover::children always allocates a content tree");

        let anchor_overlay = self.anchor.as_widget_mut().overlay(
            anchor_tree,
            layout,
            renderer,
            viewport,
            translation,
        );

        let popover_overlay = if *state == State::Open {
            Some(overlay::Element::new(Box::new(PopoverOverlay {
                anchor_bounds: layout.bounds() + translation,
                content: &mut self.content,
                tree: content_tree,
                align: self.align,
                gap: self.gap,
                trigger: self.trigger,
                match_anchor_width: self.match_anchor_width,
                flip_when_no_room: self.flip_when_no_room,
                state,
                on_open_change: self
                    .controlled
                    .as_ref()
                    .map(|controlled| controlled.on_open_change.clone()),
            })))
        } else {
            None
        };

        if anchor_overlay.is_some() || popover_overlay.is_some() {
            Some(
                overlay::Group::with_children(
                    anchor_overlay.into_iter().chain(popover_overlay).collect(),
                )
                .overlay(),
            )
        } else {
            None
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Popover<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: 'a + renderer::Renderer,
{
    fn from(popover: Popover<'a, Message, Theme, Renderer>) -> Self {
        Element::new(popover)
    }
}

/// The floating panel itself, live only while `*state == State::Open`.
/// Holds a raw `&'b mut State` back into the owning [`Popover`]'s own tree
/// state — the same "overlay mutates state living in its parent widget's
/// tree" technique `iced_widget::overlay::menu::Overlay` uses for its own
/// `hovered_option` — so closing (leave-both-regions, or `Escape`) can
/// flip it directly without a round-trip through a `Message`.
struct PopoverOverlay<'a, 'b, Message, Theme, Renderer> {
    anchor_bounds: Rectangle,
    content: &'b mut Element<'a, Message, Theme, Renderer>,
    tree: &'b mut widget::Tree,
    align: PopoverAlign,
    gap: f32,
    trigger: PopoverTrigger,
    /// See [`Popover::match_anchor_width`].
    match_anchor_width: bool,
    /// See [`Popover::flip_when_no_room`].
    flip_when_no_room: bool,
    state: &'b mut State,
    /// `Some` exactly when the owning [`Popover`] is in controlled mode
    /// (see [`Popover::open`]) — cloned from that same [`Controlled`]'s
    /// `Rc` at `overlay()` construction time, never `None` there and then
    /// `Some` here (or vice versa).
    on_open_change: Option<Rc<dyn Fn(bool) -> Message + 'a>>,
}

impl<Message, Theme, Renderer> PopoverOverlay<'_, '_, Message, Theme, Renderer> {
    /// Closes this popover — the one place every close condition below
    /// (`Escape`, an outside press, a `Hover` leave, and — uncontrolled
    /// `Click` only — a captured activation event) routes through.
    /// Controlled mode (`self.on_open_change: Some`, see [`Popover::
    /// open`]) publishes `on_open_change(false)` and leaves `*self.state`
    /// alone for `Popover::diff` to resync from the caller's own next
    /// `view()`; uncontrolled mode flips `*self.state` directly, exactly
    /// as this widget did before controlled mode existed.
    fn close(&mut self, shell: &mut Shell<'_, Message>) {
        match &self.on_open_change {
            Some(on_open_change) => shell.publish((on_open_change)(false)),
            None => {
                *self.state = State::Closed;
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
    }
}

impl<Message, Theme, Renderer> overlay::Overlay<Message, Theme, Renderer>
    for PopoverOverlay<'_, '_, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer,
{
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        // See `Popover::match_anchor_width`'s doc: pinning both `min` and
        // `max` to the same value forces `content`'s resolved width to
        // exactly that value regardless of whether it's `Length::Fill`
        // (takes `max` when unconstrained) or `Length::Shrink` (still
        // clamped into `[min, max]` by `Limits::resolve` — verified against
        // `iced_core-0.14.0/src/layout/limits.rs`), without needing to know
        // which one `content`'s own top-level widget happens to use.
        let limits = if self.match_anchor_width {
            let width = self.anchor_bounds.width.min(bounds.width);
            layout::Limits::new(Size::new(width, 0.0), Size::new(width, bounds.height))
        } else {
            layout::Limits::new(Size::ZERO, bounds)
        };
        let content_layout = self
            .content
            .as_widget_mut()
            .layout(self.tree, renderer, &limits);
        let content_size = content_layout.size();

        let x = match self.align {
            PopoverAlign::Start => self.anchor_bounds.x,
            PopoverAlign::End => {
                self.anchor_bounds.x + self.anchor_bounds.width - content_size.width
            }
        }
        .clamp(0.0, (bounds.width - content_size.width).max(0.0));

        let below = self.anchor_bounds.y + self.anchor_bounds.height + self.gap;
        // See `Popover::flip_when_no_room`'s doc — only checked when opted
        // into, so every existing caller keeps today's always-below `y`.
        let y = if self.flip_when_no_room && below + content_size.height > bounds.height {
            (self.anchor_bounds.y - self.gap - content_size.height).max(0.0)
        } else {
            below
        };

        layout::Node::with_children(content_size, vec![content_layout]).translate(Vector::new(x, y))
    }

    fn update(
        &mut self,
        event: &Event,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let content_layout = layout
            .children()
            .next()
            .expect("PopoverOverlay::layout always lays out its content");
        let content_bounds = layout.bounds();

        self.content.as_widget_mut().update(
            self.tree,
            event,
            content_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            &Rectangle::with_size(Size::INFINITE),
        );

        // `Click` mode: `content` just captured a genuine *activation*
        // event (a press/release or `Enter`/`Space` — see the free fn
        // `is_activation_event`) — close regardless of whether it also
        // published a `Message`, before the generic `Escape`/outside
        // checks below run. Scoped to activation events only: `content`
        // capturing a `WheelScrolled` while scrolling a long menu (e.g.
        // `menu_button::MenuList::update`'s own wheel-scroll arm) must not
        // close the menu. Never runs in
        // controlled mode at all (`Popover::open`'s doc, point 1) — a
        // controlled caller (e.g. `option_picker`, whose search field and
        // row list both capture plenty of non-activation events) decides
        // for itself when to close.
        if self.on_open_change.is_none()
            && self.trigger == PopoverTrigger::Click
            && is_activation_event(event)
            && shell.is_event_captured()
        {
            self.close(shell);
            return;
        }

        if shell.is_event_captured() {
            return;
        }

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => {
                self.close(shell);
                shell.capture_event();
            }
            Event::Mouse(_) | Event::Window(window::Event::RedrawRequested(_))
                if self.trigger == PopoverTrigger::Hover =>
            {
                let over_popup = cursor.is_over(content_bounds);
                let over_anchor = cursor.is_over(self.anchor_bounds);
                if !over_popup && !over_anchor {
                    self.close(shell);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(iced::touch::Event::FingerPressed { .. })
                if matches!(self.trigger, PopoverTrigger::Click | PopoverTrigger::Manual) =>
            {
                // Outside press: neither the floating panel nor the
                // anchor itself (a press back on the anchor is the
                // anchor's own toggle — handled by `Popover::update`).
                let over_popup = cursor.is_over(content_bounds);
                let over_anchor = cursor.is_over(self.anchor_bounds);
                if !over_popup && !over_anchor {
                    self.close(shell);
                    // Capture so the dismiss click is absorbed here and
                    // never replayed against the base widget tree at the
                    // real cursor position (`iced_runtime::UserInterface::
                    // update` re-delivers an `Ignored` overlay event to the
                    // widget underneath) — otherwise the same click that
                    // closes the menu could also activate whatever control
                    // sits under the cursor, e.g. a destructive row. Mirrors
                    // the `Escape` branch above and the anchor's own
                    // toggle-press capture in `Popover::update`.
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let content_layout = layout
            .children()
            .next()
            .expect("PopoverOverlay::layout always lays out its content");
        self.content.as_widget().mouse_interaction(
            self.tree,
            content_layout,
            cursor,
            &Rectangle::with_size(Size::INFINITE),
            renderer,
        )
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let content_layout = layout
            .children()
            .next()
            .expect("PopoverOverlay::layout always lays out its content");
        // The panel's own bounds: iced draws an overlay in a layer
        // clipped to them anyway, and a stack inside opens its upper layers
        // at this viewport, where an unbounded one drops their text.
        self.content.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            content_layout,
            cursor,
            &layout.bounds(),
        );
    }

    fn operate(
        &mut self,
        layout: layout::Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        let content_layout = layout
            .children()
            .next()
            .expect("PopoverOverlay::layout always lays out its content");
        self.content
            .as_widget_mut()
            .operate(self.tree, content_layout, renderer, operation);
    }
}

/// Whether `event` is the kind of interaction uncontrolled
/// [`PopoverTrigger::Click`]'s auto-close treats as "content just
/// activated something" — a pointer/touch press or release, or a keyboard
/// `Enter`/`Space` — the only kinds worth auto-closing the panel over even
/// when `content` captured them. Everything else (`WheelScrolled`, any
/// other key, `CursorMoved`, …) must never trigger that auto-close, no
/// matter what `content`'s own `update` did with it — see
/// `menu_button::MenuList::update`'s `WheelScrolled` arm, which captures
/// the event too (so the scroll itself doesn't fall through to whatever's
/// behind the open panel), and is indistinguishable here from a genuine
/// row selection without this check (scrolling a long
/// `pick_list`/`menu_button` menu with the mouse wheel would close it).
///
/// `menu_button::MenuList`'s own row `canvas::Program` — the only
/// uncontrolled-`Click`-mode content in this crate today — activates a
/// row on `ButtonPressed`/`FingerPressed` (not on release: it's a single
/// hand-drawn `canvas`, not a real press-then-release button pair) and on
/// `Enter` (never `Space`). This function is deliberately a little wider
/// than that one caller strictly needs — also matching a release and
/// `Space` — so it stays correct for any future uncontrolled-`Click`
/// content that activates on release or `Space` instead, without needing
/// a second look at this fn.
/// Whether `event` is a keyboard key that should open an uncontrolled
/// `PopoverTrigger::Click` popover when its anchor's own `Focusable`
/// wrapper just captured it while focused (see `Popover::update`'s
/// own comment) — `Enter`/`Space` (the same pair `Focusable`
/// itself treats as "activate") plus a trailing `ArrowDown`, the native
/// `<select>`/combobox "Down opens the menu" convention.
fn is_open_key(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(
                keyboard::key::Named::Enter
                    | keyboard::key::Named::Space
                    | keyboard::key::Named::ArrowDown
            ),
            ..
        })
    )
}

fn is_activation_event(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::ButtonReleased(_))
            | Event::Touch(
                iced::touch::Event::FingerPressed { .. } | iced::touch::Event::FingerLifted { .. }
            )
            | Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(
                    keyboard::key::Named::Enter | keyboard::key::Named::Space
                ),
                ..
            })
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::key::{Named, Physical};
    use iced::Point;

    /// Notes the viewport it is drawn with.
    struct ViewportProbe(std::rc::Rc<std::cell::Cell<Option<Rectangle>>>);

    impl<Message> Widget<Message, iced::Theme, iced::Renderer> for ViewportProbe {
        fn size(&self) -> Size<Length> {
            Size::new(Length::Fixed(80.0), Length::Fixed(40.0))
        }

        fn layout(
            &mut self,
            _tree: &mut widget::Tree,
            _renderer: &iced::Renderer,
            _limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(Size::new(80.0, 40.0))
        }

        fn draw(
            &self,
            _tree: &widget::Tree,
            _renderer: &mut iced::Renderer,
            _theme: &iced::Theme,
            _style: &renderer::Style,
            _layout: layout::Layout<'_>,
            _cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.0.set(Some(*viewport));
        }
    }

    /// The panel is drawn with its own bounds as the viewport, never
    /// an unbounded one (a stack inside drops its text at that viewport).
    #[test]
    fn the_panel_is_drawn_within_its_bounds() {
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let popover: Element<'_, ()> = Popover::new(
            // font-scan-allow: a test's anchor, laid out but never drawn.
            iced::widget::text("Anchor"),
            Element::new(ViewportProbe(seen.clone())),
        )
        // `Click`: a hover popover closes on the redraw, the pointer away.
        .trigger(PopoverTrigger::Click)
        .force_open(true)
        .into();
        let mut ui = iced_test::simulator(popover);
        ui.snapshot(&iced::Theme::Dark).expect("drawn");
        let viewport = seen.get().expect("the open panel is drawn");
        assert_eq!(viewport.size(), Size::new(80.0, 40.0), "{viewport:?}");
    }

    fn key_pressed(key: Named) -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            modified_key: keyboard::Key::Named(key),
            physical_key: Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat: false,
        })
    }

    #[test]
    fn pointer_and_touch_press_or_release_are_activation_events() {
        assert!(is_activation_event(&Event::Mouse(
            mouse::Event::ButtonPressed(mouse::Button::Left)
        )));
        assert!(is_activation_event(&Event::Mouse(
            mouse::Event::ButtonReleased(mouse::Button::Left)
        )));
        assert!(is_activation_event(&Event::Touch(
            iced::touch::Event::FingerPressed {
                id: iced::touch::Finger(0),
                position: Point::ORIGIN,
            }
        )));
        assert!(is_activation_event(&Event::Touch(
            iced::touch::Event::FingerLifted {
                id: iced::touch::Finger(0),
                position: Point::ORIGIN,
            }
        )));
    }

    #[test]
    fn enter_and_space_are_activation_events() {
        assert!(is_activation_event(&key_pressed(Named::Enter)));
        assert!(is_activation_event(&key_pressed(Named::Space)));
    }

    #[test]
    fn wheel_scroll_is_never_an_activation_event() {
        // The case this fn exists for: `menu_button::MenuList::update`
        // captures a `WheelScrolled` event while scrolling a long menu —
        // that capture must never look like a row activation to
        // `PopoverOverlay::update`.
        assert!(!is_activation_event(&Event::Mouse(
            mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }
        )));
    }

    #[test]
    fn enter_space_and_arrow_down_are_open_keys() {
        assert!(is_open_key(&key_pressed(Named::Enter)));
        assert!(is_open_key(&key_pressed(Named::Space)));
        assert!(is_open_key(&key_pressed(Named::ArrowDown)));
    }

    #[test]
    fn arrow_up_and_escape_are_never_open_keys() {
        assert!(!is_open_key(&key_pressed(Named::ArrowUp)));
        assert!(!is_open_key(&key_pressed(Named::Escape)));
    }

    #[test]
    fn cursor_moves_and_other_keys_are_never_activation_events() {
        assert!(!is_activation_event(&Event::Mouse(
            mouse::Event::CursorMoved {
                position: Point::ORIGIN,
            }
        )));
        assert!(!is_activation_event(&key_pressed(Named::ArrowDown)));
        assert!(!is_activation_event(&key_pressed(Named::Escape)));
    }
}
