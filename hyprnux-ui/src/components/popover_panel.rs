//! `popover_panel` — a floating panel a trigger opens and closes: a small
//! form of toggles and choices (filters, view options) that applies as the
//! user goes, with [`panel_footer`] at its end. Built on [`Popover`]'s
//! controlled `Click` mode; the app owns `is_open`.
//!
//! The panel behaves like a menu, not a dialog:
//! - it draws on the in-app `Role::Menu` glass (the flat `Thick`/`Raised`
//!   tint outside `MaterialMode::Glass`), never the compositor's, and
//!   covers whatever glass items sit underneath it;
//! - `Tab` and `Shift+Tab` stay inside it, wrapping;
//! - `Escape` closes it, even from a control inside, and is never seen by
//!   the app as a shortcut;
//! - opening it puts the focus on its first control, with its ring;
//! - it is keyboard-modal, like a menu: a key the controls inside leave
//!   unused never reaches the page or the app's shortcuts;
//! - a press outside closes it and is absorbed, so it never also presses
//!   the control under the pointer; a press inside never reaches the page;
//! - the trigger keeps its own focus underneath while the panel is open
//!   (no key reaches it), so the focus is back on it once the panel
//!   closes;
//! - each opening starts fresh: nothing inside keeps the focus from the
//!   last time.
//!
//! One panel is open at a time: the press on a second trigger lands
//! outside the open panel, which closes and takes it.
//!
//! [`results_panel`] is the same panel under a field the person keeps
//! typing in (a search's live results): it is never keyboard-modal, never
//! takes the focus, and a press on the field never toggles it. The focus
//! stays in the field: give it [`crate::primitives::search_field_with_keys`],
//! move a highlighted result with `Up`/`Down` ([`next_result`]), open it on
//! `Enter`; `Escape` closes the panel. The rows are no Tab stops: `Tab`
//! leaves the field for what follows it on the page.

use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell};
use iced::keyboard::{self, key};
use iced::widget::{column, container, row, Space, Stack};
use iced::{Background, Element, Event, Length, Rectangle, Size, Theme, Vector};

use super::focus::{cycle_focus, FocusFirst, HideFocusables};
use super::menu_button::{menu_border, menu_flat_style, menu_glass};
use super::popover::{Popover, PopoverAlign, PopoverTrigger};
use crate::contrast::composite;
use crate::internal::sized_underlay::content_sized_underlay;
use crate::internal::subsurface::occluder;
use crate::primitives::{self, ButtonSize};
use crate::theme::{ButtonVariant, HyprnuxTheme, MaterialMode};

/// Where a [`popover_panel`] opens and how wide it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelOptions {
    /// Which edge of the panel lines up with the trigger's.
    pub align: PopoverAlign,
    /// The panel's width in logical px; its height follows its content.
    pub width: f32,
}

impl Default for PanelOptions {
    fn default() -> Self {
        Self {
            align: PopoverAlign::End,
            width: 360.0,
        }
    }
}

/// `trigger` opening `content` in a floating panel below it (above it when
/// the window has no room below). `trigger` is a control that takes its own
/// `Enter`/`Space`, such as [`crate::primitives::menu_trigger`]: a press on
/// it sends `on_open_change(!is_open)`, and those keys while it holds the
/// focus `on_open_change(true)`; an outside press or `Escape` sends
/// `on_open_change(false)`. `content`
/// gets the panel's padding; end it with [`panel_footer`]. See the module
/// doc for the keyboard and focus contract.
pub fn popover_panel<'a, Message: Clone + 'a>(
    trigger: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    is_open: bool,
    on_open_change: impl Fn(bool) -> Message + 'a,
    options: PanelOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    floating_panel(
        trigger.into(),
        content.into(),
        is_open,
        on_open_change,
        true,
        options,
        theme,
    )
}

/// `content` in a [`popover_panel`]'s floating panel under `field` while
/// `is_open`, for results that follow what the person types (a search over
/// a whole app). Unlike [`popover_panel`], the field keeps the keyboard:
/// a press on it focuses it and never toggles the panel, the panel never
/// takes the focus and takes no key, so typing goes on in the field, and
/// nothing inside is a Tab stop. `Escape` and a press outside both the
/// field and the panel send `on_dismiss` (the press is absorbed, so it
/// never presses what is under it); a press on the panel's own ground
/// never reaches the page. The app owns `is_open` (say, while the query is
/// not empty) and the highlighted result: see the module doc for the keys.
pub fn results_panel<'a, Message: Clone + 'a>(
    field: impl Into<Element<'a, Message>>,
    content: impl Into<Element<'a, Message>>,
    is_open: bool,
    on_dismiss: Message,
    options: PanelOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    floating_panel(
        field.into(),
        content.into(),
        is_open,
        move |_| on_dismiss.clone(),
        false,
        options,
        theme,
    )
}

/// The result a [`results_panel`]'s highlight moves to from `current`,
/// among `count`: the next one (`forward`, for `Down`) or the previous
/// one, wrapping as a menu's rows do. From no highlight, or one past the
/// results, `Down` takes the first and `Up` the last. `None` when there is
/// no result.
pub fn next_result(current: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let next = match current.filter(|&index| index < count) {
        None if forward => 0,
        None => count - 1,
        Some(index) if forward => (index + 1) % count,
        Some(index) => (index + count - 1) % count,
    };
    Some(next)
}

/// [`popover_panel`] (`modal`) and [`results_panel`]: `content` padded in
/// the panel's material, under `anchor` while `is_open`.
fn floating_panel<'a, Message: Clone + 'a>(
    anchor: Element<'a, Message>,
    content: Element<'a, Message>,
    is_open: bool,
    on_open_change: impl Fn(bool) -> Message + 'a,
    modal: bool,
    options: PanelOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii().medium;
    let padded = container(content)
        .padding(theme.spacing().md)
        .width(Length::Fill);
    let guarded = PanelGuard {
        content: padded.into(),
        is_open,
        close: on_open_change(false),
        margin: theme.spacing().sm,
        modal,
    };
    let panel = panel_surface(Element::new(guarded), options.width, radius, theme);
    let trigger = if modal {
        PopoverTrigger::Click
    } else {
        PopoverTrigger::Manual
    };

    Popover::new(anchor, panel)
        .trigger(trigger)
        .open_on_trigger_key(modal)
        .align(options.align)
        .gap(theme.spacing().xxs)
        .flip_when_no_room(true)
        .open(is_open, on_open_change)
        .into()
}

/// The end of a [`popover_panel`]: a divider, `reset_label` as a link at
/// the start and `done_label` as the primary button at the end. `on_reset`
/// `None` shows the reset label dimmed, with nothing to reset.
pub fn panel_footer<'a, Message: Clone + 'a>(
    reset_label: &'a str,
    on_reset: Option<Message>,
    done_label: &'a str,
    on_done: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let reset = match on_reset {
        Some(on_reset) => primitives::link_button(reset_label, on_reset, theme),
        None => primitives::link_button_disabled(reset_label, theme),
    };
    let done = primitives::button_sized(
        done_label,
        ButtonVariant::Primary,
        ButtonSize::Small,
        on_done,
        theme,
    );
    column![
        primitives::divider(theme),
        row![reset, Space::new().width(Length::Fill), done].align_y(iced::Alignment::Center),
    ]
    .spacing(theme.spacing().sm)
    .into()
}

/// The panel's material, sized to its content: the menus' in-app
/// `Role::Menu` glass and hairline border in `MaterialMode::Glass`, their
/// flat tint otherwise, made opaque over the window's own so the page under
/// the panel never shows through its text. Like a menu, never the
/// compositor's glass, whose capsule shape and clear preset don't fit a
/// panel of text.
fn panel_surface<'a, Message: 'a>(
    content: Element<'a, Message>,
    width: f32,
    radius: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if !matches!(theme.material_mode(), MaterialMode::Glass(_)) {
        let flat = menu_flat_style(radius, theme);
        let ground = theme.opaque_base();
        return container(content)
            .width(Length::Fixed(width))
            .style(move |t: &Theme| {
                let style = flat(t);
                let background = match style.background {
                    Some(Background::Color(tint)) => composite(tint, ground),
                    _ => ground,
                };
                container::Style {
                    background: Some(background.into()),
                    ..style
                }
            })
            .into();
    }

    let underlay: Element<'a, Message> = Stack::new()
        .push(menu_glass(radius, "popover-panel", theme))
        .push(menu_border(radius, theme))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    // A glass item under the panel falls back to in-app glass while
    // covered, instead of its subsurface painting through.
    occluder(content_sized_underlay(
        content,
        underlay,
        Length::Fixed(width),
        Length::Shrink,
    ))
}

/// Whether `event` is a press of the pointer or a finger.
fn is_press(event: &Event) -> bool {
    matches!(
        event,
        Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(iced::touch::Event::FingerPressed { .. })
    )
}

/// Whether `event` is `Escape` going down.
fn is_escape(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key::Key::Named(key::Named::Escape),
            ..
        })
    )
}

/// Wraps a [`popover_panel`]'s content: takes `Escape` before any control
/// inside does (a focused control would otherwise blur on it and keep the
/// panel open), keeps `Tab` inside, absorbs every other key and the presses
/// that land on the panel, and forgets the content's state once the panel
/// closes. A [`results_panel`]'s (`modal: false`) only absorbs the presses
/// on the panel and forgets its state: the keys stay the field's, and its
/// focusables are hidden from operations, so none is a Tab stop.
struct PanelGuard<'a, Message> {
    content: Element<'a, Message>,
    is_open: bool,
    close: Message,
    /// Space kept around the focus when `Tab` scrolls to it.
    margin: f32,
    /// Keyboard-modal, the focus on the first control on opening.
    modal: bool,
}

/// Whether the panel was open at the last rebuild, and whether it just
/// opened and its first control still has to take the focus.
#[derive(Debug, Clone, Copy, Default)]
struct GuardState {
    was_open: bool,
    focus_pending: bool,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for PanelGuard<'_, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<GuardState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(GuardState {
            was_open: self.is_open,
            focus_pending: self.is_open && self.modal,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<GuardState>();
        let closed = state.was_open && !self.is_open;
        if !state.was_open && self.is_open && self.modal {
            state.focus_pending = true;
        }
        state.was_open = self.is_open;
        if closed {
            // The next opening starts fresh: no control keeps the focus,
            // a scroll or a hover from this one.
            tree.children = vec![Tree::new(&self.content)];
        } else {
            tree.diff_children(std::slice::from_ref(&self.content));
        }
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
        if self.modal {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        } else {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut HideFocusables(operation),
            );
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
        let state = tree.state.downcast_mut::<GuardState>();
        if std::mem::take(&mut state.focus_pending) {
            // The first event since the panel opened: it is laid out now.
            let mut first = FocusFirst::default();
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut first,
            );
            shell.request_redraw();
        }
        if self.modal && is_escape(event) {
            shell.publish(self.close.clone());
            shell.capture_event();
            return;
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
        if shell.is_event_captured() {
            return;
        }
        if !self.modal {
            if is_press(event) && cursor.is_over(layout.bounds()) {
                shell.capture_event();
            }
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: key::Key::Named(key::Named::Tab),
            modifiers,
            ..
        }) = event
        {
            cycle_focus(
                &mut self.content,
                &mut tree.children[0],
                layout,
                renderer,
                !modifiers.shift(),
                self.margin,
            );
            shell.capture_event();
            shell.request_redraw();
        } else if matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { .. })) {
            // Keyboard-modal: the page under the panel and the app's
            // shortcuts see none of the keys the controls inside left.
            shell.capture_event();
        } else if is_press(event) && cursor.is_over(layout.bounds()) {
            // A press on the panel's own ground: the page under it must
            // not see it, nor the trigger lose its focus to it.
            shell.capture_event();
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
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
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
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
    use crate::components::focus::Focusable;
    use iced::widget::Id;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Open(bool),
        A,
        B,
        Under,
        Typed(String),
        Dismiss,
        Key(crate::primitives::SearchFieldKey),
    }

    /// A focusable button sending `message`, named `id`.
    fn named(id: &'static str, message: Msg, theme: &HyprnuxTheme) -> Element<'static, Msg> {
        // font-scan-allow: a test's focus target, never drawn.
        let button = iced::widget::button(iced::widget::text(id)).on_press(message.clone());
        Focusable::new(button, 4.0, theme)
            .on_activate(message)
            .id(Id::new(id))
            .into()
    }

    /// An open panel holding buttons `a` and `b`, at the window's left, and
    /// a button `under` at its right, away from the panel.
    fn page(theme: &HyprnuxTheme) -> Element<'static, Msg> {
        let content = iced::widget::column![named("a", Msg::A, theme), named("b", Msg::B, theme)];
        let panel = popover_panel(
            crate::primitives::menu_trigger(None, "Filters", None, false, theme),
            content,
            true,
            Msg::Open,
            PanelOptions {
                align: PopoverAlign::Start,
                width: 200.0,
            },
            theme,
        );
        row![
            panel,
            Space::new().width(Length::Fill),
            named("under", Msg::Under, theme)
        ]
        .into()
    }

    /// A closed panel behind a `menu_trigger` opens on a press, and on
    /// `Enter` once the trigger holds the focus.
    #[test]
    fn the_trigger_opens_the_panel_from_the_keyboard() {
        let theme = HyprnuxTheme::new(true);
        let trigger = iced::widget::container(crate::primitives::menu_trigger(
            None, "Filters", None, false, &theme,
        ))
        .id(Id::new("trigger"));
        let panel = popover_panel(
            trigger,
            named("a", Msg::A, &theme),
            false,
            Msg::Open,
            PanelOptions::default(),
            &theme,
        );
        let mut ui = iced_test::simulator(panel);
        ui.click(Id::new("trigger")).expect("on screen");
        ui.tap_key(key::Named::Enter);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Msg::Open(true), Msg::Open(true)]
        );
    }

    #[test]
    fn escape_closes_the_panel_from_a_control_inside() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(page(&theme));
        ui.click(Id::new("a")).expect("in the panel");
        ui.tap_key(key::Named::Escape);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Msg::A, Msg::Open(false)]
        );
    }

    #[test]
    fn opening_focuses_the_first_control() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(page(&theme));
        ui.tap_key(key::Named::Enter);
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [Msg::A]);
    }

    /// Keys the panel's controls leave are taken: a shortcut such as `/`
    /// never reaches the app behind it.
    #[test]
    fn no_key_leaks_to_the_page() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(page(&theme));
        for key in [
            key::Key::Character("/".into()),
            key::Key::Character("k".into()),
            key::Key::Named(key::Named::ArrowDown),
        ] {
            assert_eq!(
                ui.tap_key(key.clone()),
                iced::event::Status::Captured,
                "{key:?}"
            );
        }
    }

    #[test]
    fn tab_wraps_inside_the_panel() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(page(&theme));
        // From a (focused on opening) to b, then back to a: `under` on the
        // page is never reached.
        for _ in 0..2 {
            ui.tap_key(key::Named::Tab);
        }
        ui.tap_key(key::Named::Enter);
        ui.tap_key(key::Named::Tab);
        ui.tap_key(key::Named::Enter);
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [Msg::A, Msg::B]);
    }

    #[test]
    fn an_outside_press_closes_without_pressing_what_is_under_it() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(page(&theme));
        ui.click(Id::new("under")).expect("on the page");
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [Msg::Open(false)]);
    }

    /// An open [`results_panel`] under a text field `field`, holding the
    /// button `a`, and a button `under` away from it.
    fn results(theme: &HyprnuxTheme) -> Element<'static, Msg> {
        // font-scan-allow: a test's field, never drawn.
        let field = iced::widget::text_input("", "")
            .on_input(Msg::Typed)
            .id(Id::new("field"));
        let panel = results_panel(
            field,
            named("a", Msg::A, theme),
            true,
            Msg::Dismiss,
            PanelOptions {
                align: PopoverAlign::Start,
                width: 200.0,
            },
            theme,
        );
        row![
            panel,
            Space::new().width(Length::Fill),
            named("under", Msg::Under, theme)
        ]
        .into()
    }

    /// The results never take the focus, a press on the field focuses it
    /// without closing them, and every key typed reaches the field.
    #[test]
    fn typing_goes_on_in_the_field_under_its_results() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(results(&theme));
        ui.tap_key(key::Named::Enter);
        ui.click(Id::new("field")).expect("the field");
        ui.typewrite("fond");
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            ["f", "fo", "fon", "fond"].map(|typed| Msg::Typed(typed.into()))
        );
    }

    #[test]
    fn escape_or_an_outside_press_dismisses_the_results() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(results(&theme));
        ui.click(Id::new("field")).expect("the field");
        ui.tap_key(key::Named::Escape);
        ui.click(Id::new("under")).expect("on the page");
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Msg::Dismiss, Msg::Dismiss]
        );
    }

    /// An open [`results_panel`] under a `search_field_with_keys` named
    /// `field` that reports every key, holding the results `a` and `b`, and
    /// a button `under` away from it.
    fn walked(theme: &HyprnuxTheme) -> Element<'static, Msg> {
        let field = crate::primitives::search_field_with_keys(
            "",
            "fo",
            Msg::Typed,
            Msg::Dismiss,
            "field",
            |key| Some(Msg::Key(key)),
            theme,
        );
        let content = iced::widget::column![named("a", Msg::A, theme), named("b", Msg::B, theme)];
        let panel = results_panel(
            field,
            content,
            true,
            Msg::Dismiss,
            PanelOptions {
                align: PopoverAlign::Start,
                width: 200.0,
            },
            theme,
        );
        row![
            container(panel).width(240.0),
            Space::new().width(Length::Fill),
            named("under", Msg::Under, theme)
        ]
        .into()
    }

    #[test]
    fn the_highlight_wraps_both_ways() {
        assert_eq!(next_result(None, 3, true), Some(0));
        assert_eq!(next_result(None, 3, false), Some(2));
        assert_eq!(next_result(Some(0), 3, true), Some(1));
        assert_eq!(next_result(Some(2), 3, true), Some(0));
        assert_eq!(next_result(Some(0), 3, false), Some(2));
        // A highlight past results that shrank starts over.
        assert_eq!(next_result(Some(5), 3, true), Some(0));
        assert_eq!(next_result(None, 0, true), None);
        assert_eq!(next_result(Some(0), 0, false), None);
    }

    /// Up and Down reach the app from the field, never a result row, and
    /// move the highlight the app keeps; Enter opens the highlighted one.
    #[test]
    fn the_arrows_walk_the_results_from_the_field() {
        use crate::primitives::SearchFieldKey;
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(walked(&theme));
        ui.click(Id::new("field")).expect("the field");
        for key in [
            key::Named::ArrowDown,
            key::Named::ArrowDown,
            key::Named::ArrowUp,
            key::Named::Enter,
        ] {
            ui.tap_key(key);
        }
        let messages: Vec<Msg> = ui.into_messages().collect();
        assert_eq!(
            messages,
            [
                SearchFieldKey::Down,
                SearchFieldKey::Down,
                SearchFieldKey::Up,
                SearchFieldKey::Enter
            ]
            .map(Msg::Key)
        );
        let results = 2;
        let mut highlight = None;
        let mut opened = None;
        for message in messages {
            match message {
                Msg::Key(SearchFieldKey::Enter) => opened = highlight,
                Msg::Key(key) => {
                    highlight = next_result(highlight, results, key == SearchFieldKey::Down);
                }
                _ => {}
            }
        }
        assert_eq!(opened, Some(0), "down, down, up: the first result");
    }

    /// Escape closes the results once, and the field keeps the focus: the
    /// next letter is still typed in it.
    #[test]
    fn escape_closes_the_results_and_the_field_keeps_the_focus() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(walked(&theme));
        ui.click(Id::new("field")).expect("the field");
        ui.tap_key(key::Named::Escape);
        ui.typewrite("x");
        let messages: Vec<Msg> = ui.into_messages().collect();
        assert_eq!(messages.first(), Some(&Msg::Dismiss));
        assert!(
            matches!(messages.as_slice(), [Msg::Dismiss, Msg::Typed(_)]),
            "{messages:?}"
        );
    }

    /// The Tab order goes from the field to what follows it on the page:
    /// the result rows are no Tab stops.
    #[test]
    fn tab_from_the_field_skips_the_results() {
        let theme = HyprnuxTheme::new(true);
        let mut ui = iced_test::simulator(walked(&theme));
        let mut stops: Vec<Option<Id>> = Vec::new();
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Focusable { id, .. } = candidate {
                stops.push(id.cloned());
            }
            None::<()>
        });
        let field = stops.iter().position(|id| *id == Some(Id::new("field")));
        let under = stops.iter().position(|id| *id == Some(Id::new("under")));
        assert!(field.is_some() && under > field, "{stops:?}");
        for row in ["a", "b"] {
            assert!(!stops.contains(&Some(Id::new(row))), "{row} in {stops:?}");
        }
    }

    /// Closing forgets the focus a control inside held.
    #[test]
    fn each_opening_starts_fresh() {
        use iced::advanced::widget::operation::{black_box, focusable, Outcome};
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, 400.0));
        let guard = |is_open: bool| -> Element<'static, Msg> {
            Element::new(PanelGuard {
                content: named("a", Msg::A, &theme),
                is_open,
                close: Msg::Open(false),
                margin: 8.0,
                modal: true,
            })
        };
        let focused = |shown: &mut Element<'static, Msg>, tree: &mut Tree| {
            let node = shown.as_widget_mut().layout(tree, &renderer, &limits);
            let mut find = focusable::find_focused();
            shown.as_widget_mut().operate(
                tree,
                Layout::new(&node),
                &renderer,
                &mut black_box(&mut find),
            );
            matches!(find.finish(), Outcome::Some(_))
        };

        let mut shown = guard(true);
        let mut tree = Tree::new(&shown);
        let node = shown.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut focus = focusable::focus::<()>(Id::new("a"));
        shown
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut focus);
        assert!(focused(&mut shown, &mut tree));

        for (is_open, kept) in [(true, true), (false, false), (true, false)] {
            let mut shown = guard(is_open);
            tree.diff(shown.as_widget());
            assert_eq!(focused(&mut shown, &mut tree), kept, "open {is_open}");
        }
    }
}
