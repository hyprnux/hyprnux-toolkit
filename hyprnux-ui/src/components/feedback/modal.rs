//! Modal overlays over the page as it is: keeping keyboard input inside, and
//! the Escape and confirm key subscriptions.

use super::*;

/// Draws `base` as it is, with `dialog` centered on top of it: no veil
/// ([`Veil::None`]), so the page behind is neither blurred, greyed nor
/// darkened, and a translucent window keeps its transparency. A transparent
/// full-window layer still takes every press outside the dialog (dismissing)
/// and the pointer. The dialog panel itself may be glass.
///
/// A glass veil is opt-in, through [`modal_overlay_maybe_with`]:
/// [`Veil::Glass`] is a full-window scrim of real blurred backdrop-sampling
/// glass (the `small` slot's look, see `theme.glass(Role::Scrim)`) and
/// [`Veil::Blur`] a blurring one.
///
/// The [`Veil::Glass`] scrim deliberately draws through [`BackdropGlassProgram`] directly —
/// the same in-app shader every `glass_item` falls back to — rather than
/// [`crate::primitives::glass_panel`]/[`crate::components::glass_item`],
/// which would let it upgrade to real compositor glass whenever a host is
/// connected. hyprglass has no per-item shape override yet (see
/// `primitives::glass::compositor_glass_active`'s doc) — every compositor
/// glass item is a capsule at `min(w, h)/2` of its own box, which is fine
/// for the small, roughly-square panels every other `glass_item` caller
/// draws, but this scrim is `Length::Fill`-sized over the *entire window*.
/// At that near-square/full-window aspect the capsule degenerates into a
/// giant circle: all four corners fall outside it and show the page behind
/// completely unblurred and unscrimmed, with a chromatic-aberration fringe
/// along the circle's edge. The in-app shader has no such
/// restriction — it samples/blurs exactly the rectangular bounds it's
/// given — so the scrim always uses it, never the subsurface path. A flat
/// tinted layer as a further fallback isn't needed here: the shader is
/// already the same universal fallback every other glass call site in this
/// crate relies on with no separate "compositor unavailable" branch of its
/// own (`components::glass_item`'s module doc), so giving the scrim a
/// second, scrim-only fallback path would be exactly the kind of
/// special-casing this crate's built-ins avoid. `dialog_panel` (the panel
/// itself) draws its own real in-app glass too (see
/// `dialog_panel_glass`), through this exact same in-app shader, for the
/// same reason: hyprglass's compositor items are still capsule-shaped
/// with one global material, wrong for a dialog's own shape and role —
/// not because compositor sampling wouldn't correctly show this window's
/// own content, which it would.
///
/// `dialog` must be the **panel itself** — [`dialog_panel`]'s or
/// [`confirmation_dialog_panel`]'s return value, or any other shrink-sized
/// element — not `dialog`/`confirmation_dialog`'s own already-
/// `Length::Fill`-wrapped output. This function does its own centering, and
/// needs `dialog`'s *true* rendered footprint for the click-outside-to-
/// dismiss behavior below to only trigger outside it — an
/// already-full-screen wrapper would make every click read as "inside" the
/// dialog and never dismiss.
///
/// Clicking anywhere on the scrim — i.e. anywhere `dialog` doesn't itself
/// cover — or pressing `Escape`, dismisses. `on_dismiss: None` disables
/// both (no handler at all, the same `on_press: None` convention
/// `button`/`dialog_actions` already use for "not dismissable right now").
/// `Escape` still needs the caller's own [`escape_pressed`] wired into its
/// `subscription()`, mapped to the same message, exactly like every other
/// `dialog`/`confirmation_dialog` consumer already does — this function
/// only adds the click-to-dismiss half, since a plain `Element` has no
/// `Subscription` of its own to attach a key handler to.
///
/// The click-blocking technique is `iced::widget::opaque` — the same
/// "modal backdrop" idiom iced's own examples use: `dialog` is wrapped in
/// `opaque(..)`, which captures any mouse press landing within its own
/// (shrink-sized) bounds without needing a message of its own to do it, so
/// a click on the dialog panel never reaches the full-screen scrim's
/// `on_press` layered underneath it — `iced_widget::stack::Stack::update`
/// dispatches to layers top-to-bottom and stops at the first one that
/// captures the event (verified against
/// `iced_widget-0.14.2/src/stack.rs`), and `opaque` captures any press
/// over its own bounds regardless of what — if anything — its content
/// itself does with that press (`iced_widget-0.14.2/src/helpers.rs`'s
/// `Opaque::update`).
///
/// The scrim's own [`BackdropGlassProgram`] is labelled
/// `"modal-overlay-scrim"` (for logs): like every glass surface, it keys its
/// textures by its own widget instance.
///
/// The in-app-shader branch wraps the scrim in
/// `internal::subsurface::occluder`, so any `glass_item` on screen falls
/// back to in-app glass for as long as this modal is open — see
/// `glass_item.rs`'s module doc, its occluder section. The `Compositor`
/// branch
/// (`glass_item` scrim) is untouched: it needs no such fix, since both it
/// and any `glass_item` underneath already share one compositor stacking
/// order.
///
/// `base` is wrapped in [`keyboard_guard`] so a field
/// focused *before* the modal opened can't go on silently consuming
/// keystrokes typed after it opens, invisibly, behind the scrim — see that
/// function's doc. Tab is trapped in the dialog: Tab and
/// Shift+Tab loop over its controls, and the page under the scrim gets no
/// key and offers no Tab stop. A dialog with a text field opens with its
/// first one focused; otherwise the focus goes as
/// [`modal_overlay_maybe`]'s doc says. The page is rebuilt on close here, so
/// to give focus back, focus the opener by its id.
///
/// [`crate::components::glass_item`]: fn@crate::components::glass_item
pub fn modal_overlay<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: impl Into<Element<'a, Message>>,
    on_dismiss: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    modal_overlay_maybe(base, Some(dialog.into()), on_dismiss, theme)
}

/// [`modal_overlay`] with the dialog optional, for a modal that
/// opens and closes over a page that must keep its state: `base` sits in
/// the same widget tree whether `dialog` is `Some` or `None`, so opening
/// or closing the modal keeps `base`'s scroll offsets, focus and any
/// animation in progress (a side sheet under an "Abandon changes?"
/// confirmation, say). Calling [`modal_overlay`] only while a modal is
/// open rebuilds `base` each time instead, since it then moves between the
/// window's root and a stack layer.
///
/// With `None` the scrim and dialog layers are empty zero-size spaces,
/// which take no event and don't hide `base` from the pointer, and the
/// keyboard guard is off, so `base` works exactly as if it stood alone.
/// With `Some(dialog)` it is [`modal_overlay`], see its doc.
///
/// The focus follows the modal: a dialog with a text field opens with its
/// first one focused (an iced `text_input`, or a
/// [`fn@crate::primitives::secret_field`]; not a multi-line editor), however it
/// was opened. Otherwise, opened from the keyboard, the dialog's first
/// control takes it; opened with a click, nothing in the dialog takes it
/// until Tab. Closed, the control that had it when the dialog opened takes
/// it back (by an id no other control shares, else by rank) and scrolls
/// into view.
pub fn modal_overlay_maybe<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: Option<Element<'a, Message>>,
    on_dismiss: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    modal_overlay_maybe_with(base, dialog, on_dismiss, ModalOptions::default(), theme)
}

/// What [`modal_overlay_maybe_with`] draws between the page and the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Veil {
    /// A glass veil over the whole window: the small look's veil
    /// (`theme.glass(Role::Scrim)`).
    Glass,
    /// A veil that blurs and tones the page, [`HyprnuxTheme::dialog_veil_glass`]: the small
    /// look's veil tone with the fixed dialog material's blur. Keeps the backdrop's alpha.
    Blur,
    /// No visual layer, the default ([`modal_overlay_maybe`] draws it): the page shows as it
    /// is. A transparent full-window layer still takes every press outside the dialog
    /// (dismissing) and the pointer, so the page under it gets no click, hover or scroll; the
    /// keyboard and Tab stay in the dialog.
    #[default]
    None,
}

/// How [`modal_overlay_maybe_with`] draws its veil. [`Default`] is [`modal_overlay_maybe`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModalOptions {
    pub veil: Veil,
    /// Draws the veil keeping the alpha of the frame under it
    /// ([`crate::GlassPreset::keep_backdrop_alpha`]), so over a translucent window the desktop
    /// still shows through. [`Veil::Blur`] always keeps it; this forces it on [`Veil::Glass`]
    /// too. It goes with a dialog panel that keeps it as well
    /// ([`crate::components::DialogOptions`]), or the panel turns opaque over the same window.
    pub keep_backdrop_alpha: bool,
}

impl ModalOptions {
    /// `veil`, keeping the backdrop's alpha when it draws one.
    pub fn with_veil(veil: Veil) -> Self {
        Self {
            veil,
            keep_backdrop_alpha: veil != Veil::None,
        }
    }

    fn keeps_backdrop_alpha(self) -> bool {
        self.keep_backdrop_alpha || self.veil == Veil::Blur
    }
}

/// The glass the veil draws with `options`, `None` for [`Veil::None`]. Pure.
pub(super) fn veil_preset(
    options: ModalOptions,
    theme: &HyprnuxTheme,
) -> Option<crate::GlassPreset> {
    let preset = match options.veil {
        Veil::Glass => theme.glass(Role::Scrim),
        Veil::Blur => theme.dialog_veil_glass(),
        Veil::None => return None,
    };
    Some(preset.with_keep_backdrop_alpha(options.keeps_backdrop_alpha()))
}

/// [`modal_overlay_maybe`] with its veil chosen by `options` ([`ModalOptions`]):
/// [`Veil::None`] (the default, exactly [`modal_overlay_maybe`]), [`Veil::Glass`] or
/// [`Veil::Blur`]. Dismissing, the keyboard guard, the Tab trap and the focus are the same for
/// every veil. [`Veil::Blur`] always draws through the in-app shader.
pub fn modal_overlay_maybe_with<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: Option<Element<'a, Message>>,
    on_dismiss: Option<Message>,
    options: ModalOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let Some(dialog) = dialog else {
        let closed = iced::widget::stack![
            keyboard_guard(base.into(), false),
            Space::new(),
            Space::new()
        ];
        return crate::components::modal_focus::modal_focus(closed.into(), false, theme);
    };
    let Some(preset) = veil_preset(options, theme) else {
        // `Veil::None`: a transparent layer that takes the presses and the pointer.
        let mut veil = mouse_area(Space::new().width(Length::Fill).height(Length::Fill));
        if let Some(message) = on_dismiss {
            veil = veil.on_press(message);
        }
        return open_modal(base.into(), opaque(veil), dialog, theme);
    };
    // See this function's doc: the in-app shader by default, never
    // `primitives::glass_panel`'s always-on compositor-upgrade path — but
    // see `OverlayGlass`'s doc (`tokens::glass`) for the **experimental**
    // opt-in that lets this scrim take `glass_item`'s compositor path
    // anyway, for an on-screen A/B against the known capsule-shape
    // limitation described above (expected). The scrim is
    // already `Length::Fill`×`Length::Fill` either way — no sizing concern
    // like the dialog panel's content-driven height.
    let compositor =
        options.veil == Veil::Glass && theme.overlay_glass() == OverlayGlass::Compositor;
    let scrim_glass: Element<'a, Message> = if compositor {
        // Hints the `small` slot's scrim preset, plus `HintShape::InheritWindow` — the
        // parent window's own rounded box, not a caller-computed radius (a full-window scrim
        // has none of its own — see `set_inherit_shape`'s doc).
        let hints = ItemHints {
            preset: Some(hx_scrim_preset(theme.glass_looks())),
            shape: overlay_hint_shape(OverlayKind::Scrim, 0.0),
        };
        glass_item_with_hints(
            Space::new().width(Length::Fill).height(Length::Fill),
            Length::Fill,
            Length::Fill,
            preset,
            "modal-overlay-scrim",
            hints,
        )
    } else {
        let scrim: Element<'a, Message> =
            Shader::new(BackdropGlassProgram::new(preset, "modal-overlay-scrim"))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();

        // In-app path only — see `glass_item.rs`'s module doc, its
        // occluder section: marks the scrim's own
        // `Length::Fill`×`Length::Fill` bounds so *every* `glass_item`
        // currently on screen falls back to in-app glass while the modal is
        // open, instead of painting straight through the scrim that's
        // supposed to be covering the whole window.
        occluder(scrim)
    };

    let mut scrim = mouse_area(scrim_glass);
    if let Some(message) = on_dismiss {
        scrim = scrim.on_press(message);
    }
    open_modal(base.into(), scrim.into(), dialog, theme)
}

/// The open modal's layers: `base` behind its keyboard guard, the `veil`, and `dialog`
/// centered on top with Tab trapped in it.
fn open_modal<'a, Message: Clone + 'a>(
    base: Element<'a, Message>,
    veil: Element<'a, Message>,
    dialog: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // Tab and Shift+Tab loop inside the dialog, never out of it.
    let dialog_layer = crate::components::focus::trap_tab(
        container(opaque(dialog))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        theme,
    );

    let open = iced::widget::stack![keyboard_guard(base, true), veil, dialog_layer];
    crate::components::modal_focus::modal_focus(open.into(), true, theme)
}

/// Wraps `content` (only ever [`modal_overlay`]'s `base`) so it stops being
/// able to silently consume keyboard input the moment a modal opens over it
/// — without it, a `text_input` focused in `base` *before* `modal_overlay`
/// wrapped it would keep receiving and applying every keystroke the
/// dialog's own (not yet clicked into) fields didn't capture first,
/// invisibly, behind the scrim.
///
/// Root cause: `iced_widget::Stack::update` (0.14.2) forwards every event —
/// including keyboard ones — to each layer top-to-bottom until one calls
/// `Shell::capture_event()`; cursor position only ever gates *mouse*
/// interaction there, never keyboard dispatch. A `text_input` decides
/// whether to handle a `KeyPressed` purely from its own persisted
/// `is_focused` state, with no visibility/bounds check of its own. So a
/// field left focused in `base` keeps "winning" every keystroke the dialog
/// layer doesn't capture first, exactly as if the modal weren't there.
///
/// This wrapper closes that gap the same way `iced::widget::opaque` closes
/// the equivalent gap for mouse presses: it delegates every method to
/// `content` unchanged except `update`, where — before forwarding a keyboard
/// event down — it runs [`iced::advanced::widget::operation::focusable::unfocus`]
/// over `content`'s own subtree. That clears any focus already inside
/// `content`, so by the time the (still-forwarded, unmodified) event reaches
/// `content`'s own `update`, every `text_input` inside it has already lost
/// focus and ignores the keystroke — the same outcome as the user clicking
/// away first. This runs on every keyboard event for as long as the wrapper
/// is in the tree, not only the first, so nothing inside `content` can hold
/// or regain focus while the modal it's wrapped for stays open.
///
/// It also keeps the key itself out of `content` and hides
/// `content`'s Tab stops from operations (so the app's `focus_next` never
/// reaches them), while the dialog layer traps Tab in the dialog. The sweep
/// still guarantees that whatever was focused before the modal opened stops
/// being able to consume input once it has — including, through
/// `components::focus::Focusable`, a `button`/`toggle`/
/// `list_row_pressable` left keyboard-focused in `base`: the same
/// `operation::focusable::unfocus()` sweep clears its ring too, for free,
/// since it walks every `operation::Focusable` widget in the subtree, not
/// just `text_input`.
///
/// It also hands out none of `content`'s overlays (a menu, a
/// popover, a tooltip) while the dialog is open: iced draws an overlay over
/// the whole window and gives it events first, so one left open would sit
/// over the dialog and take its clicks. Its open state stays with its
/// widget, so a menu left open shows again once the dialog closes.
///
/// `active: false` ([`modal_overlay_maybe`] with no dialog) turns
/// the sweep off and leaves everything else as is: the wrapper delegates
/// its tree to `content` either way, so switching `active` never rebuilds
/// `content`.
fn keyboard_guard<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
    active: bool,
) -> Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    use iced::advanced::widget::tree::Tree;
    use iced::advanced::widget::{self, Operation, Widget};
    use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Shell};
    use iced::{Event, Rectangle, Size, Vector};

    use crate::components::focus::HideFocusables;

    struct KeyboardGuard<'a, Message, Theme, Renderer> {
        content: Element<'a, Message, Theme, Renderer>,
        active: bool,
    }

    impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
        for KeyboardGuard<'_, Message, Theme, Renderer>
    where
        Renderer: iced::advanced::Renderer,
    {
        fn tag(&self) -> widget::tree::Tag {
            self.content.as_widget().tag()
        }

        fn state(&self) -> widget::tree::State {
            self.content.as_widget().state()
        }

        fn children(&self) -> Vec<Tree> {
            self.content.as_widget().children()
        }

        fn diff(&self, tree: &mut Tree) {
            self.content.as_widget().diff(tree);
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
            self.content.as_widget_mut().layout(tree, renderer, limits)
        }

        fn draw(
            &self,
            tree: &Tree,
            renderer: &mut Renderer,
            theme: &Theme,
            style: &renderer::Style,
            layout: layout::Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
        ) {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }

        fn operate(
            &mut self,
            tree: &mut Tree,
            layout: layout::Layout<'_>,
            renderer: &Renderer,
            operation: &mut dyn Operation,
        ) {
            // Behind an open dialog, `base` offers no Tab stop, so
            // the app's Tab (`focus_next`) cycles inside the dialog only.
            if self.active {
                self.content.as_widget_mut().operate(
                    tree,
                    layout,
                    renderer,
                    &mut HideFocusables(operation),
                );
            } else {
                self.content
                    .as_widget_mut()
                    .operate(tree, layout, renderer, operation);
            }
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &Event,
            layout: layout::Layout<'_>,
            cursor: mouse::Cursor,
            renderer: &Renderer,
            clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, Message>,
            viewport: &Rectangle,
        ) {
            // Clears any focus already inside `content` *before* this same
            // event reaches its own `update` below — see this function's
            // doc for why that ordering is what makes the very keystroke
            // that would otherwise land in a hidden field instead find it
            // already unfocused.
            if self.active && matches!(event, Event::Keyboard(_)) {
                self.content.as_widget_mut().operate(
                    tree,
                    layout,
                    renderer,
                    &mut widget::operation::focusable::unfocus(),
                );
                // And a key press itself stays out of `base`, so a
                // side sheet under a confirmation doesn't trap Tab
                // behind the scrim. Releases and modifier changes still go
                // through, or `base` would keep a stale key state after the
                // dialog closes (Shift still "held", a step waiting on its
                // key's release).
                if matches!(
                    event,
                    Event::Keyboard(iced::keyboard::Event::KeyPressed { .. })
                ) {
                    return;
                }
            }

            self.content.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }

        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: layout::Layout<'_>,
            cursor: mouse::Cursor,
            viewport: &Rectangle,
            renderer: &Renderer,
        ) -> mouse::Interaction {
            self.content
                .as_widget()
                .mouse_interaction(tree, layout, cursor, viewport, renderer)
        }

        fn overlay<'b>(
            &'b mut self,
            tree: &'b mut Tree,
            layout: layout::Layout<'b>,
            renderer: &Renderer,
            viewport: &Rectangle,
            translation: Vector,
        ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
            // Iced gives an overlay every event before the widgets
            // and draws it over the whole window, so a menu `content` left
            // open would show over the dialog and take its clicks.
            if self.active {
                return None;
            }
            self.content
                .as_widget_mut()
                .overlay(tree, layout, renderer, viewport, translation)
        }
    }

    Element::new(KeyboardGuard {
        content: content.into(),
        active,
    })
}

/// Subscribes to a raw `Escape` key press, for closing/canceling a modal
/// (`dialog`/`confirmation_dialog`) while it is open, and only then.
///
/// Tab is not this: [`modal_overlay`] traps it in the dialog itself.
/// `Escape` needs no widget focus at all — it is a raw key on
/// iced's global event stream — so closing works whatever has focus.
///
/// Returns `Subscription<()>` rather than taking a `Message` to produce:
/// `Subscription::map`'s closure must be non-capturing (iced 0.14 enforces
/// this with a `const { check_zero_sized }` — see its panic message), so
/// a generic `on_close: M` captured into a `move |()| on_close.clone()`
/// closure would panic at runtime for any real, non-zero-sized `Message`
/// enum. A consumer instead writes `escape_pressed().map(|()|
/// Message::CloseDialog)` itself — a closure that returns a fixed unit
/// variant captures nothing, so it *is* zero-sized and compiles/runs
/// exactly like the `.map(Message::Variant)` idiom used everywhere else
/// in this workspace's `subscription()` methods.
///
/// The consumer includes this in its own `subscription()` only while its
/// dialog's `bool` is `true` (`Subscription::batch` with the dialog-closed
/// case contributing `Subscription::none()`).
pub fn escape_pressed() -> Subscription<()> {
    iced::event::listen_with(|event, _status, _window| match event {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }) => Some(()),
        _ => None,
    })
}

/// Subscribes to a raw `Enter` key press — the confirm-shortcut half of
/// [`dialog_actions`]' "Enter = primary, Esc = secondary" contract,
/// [`escape_pressed`]'s sibling for the opposite key. Same
/// `Subscription<()>`-not-`Subscription<Message>` shape and the same
/// reason (`Subscription::map`'s non-capturing-closure requirement — see
/// `escape_pressed`'s doc): a consumer maps it itself, e.g.
/// `dialog_confirm_pressed().map(|()| Message::SaveDialog)`.
///
/// A consumer includes this in its own `subscription()` only while its
/// dialog is open **and** its primary action is currently enabled (i.e.
/// the `on_primary` it passed to `dialog_actions` was `Some`) —
/// `Subscription::batch` contributing `Subscription::none()` otherwise, the
/// same scoping `escape_pressed` already documents for "while the dialog
/// is open". This is the "wrapper the dialog uses" `dialog_actions`' own
/// doc points to: the dialog's `view()` renders the button row, its
/// `subscription()` wires this and `escape_pressed()` to the same two
/// messages, and the two stay in lockstep by construction since both are
/// driven from the same `Option<Message>` the caller already has.
pub fn dialog_confirm_pressed() -> Subscription<()> {
    iced::event::listen_with(|event, _status, _window| match event {
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            ..
        }) => Some(()),
        _ => None,
    })
}
