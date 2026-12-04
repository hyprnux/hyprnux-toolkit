//! `shortcut_field` — an editable Hyprland-bind capture control, the
//! interactive half of `components::keycaps`/`shortcut::Shortcut` (which
//! only display a shortcut): shows the current [`Shortcut`] as keycaps
//! inside the same single-frame look `primitives::text_field`/`pick_list`'s
//! trigger use (`HyprnuxTheme::input_style` — this widget borrows that
//! style closure rather than inventing its own field chrome), and captures
//! the *next* key combination itself when clicked, with no app-level
//! `Subscription` needed.
//!
//! ## Why this is a raw [`Widget`], not a composed [`Element`] tree
//!
//! Every other interactive control in this crate that needs input
//! independent of hover/focus-by-convention is a `canvas::Program`
//! (`primitives::stepped_slider`, `primitives::pick_list`'s
//! `TriggerProgram`) — but a `canvas::Program` only ever gets `Event`s and
//! draws `Geometry`; it can't host a real child [`Element`] (here,
//! `components::keycaps_styled`'s own composed row of styled containers),
//! and hand-redrawing keycaps stroke-by-stroke inside a canvas would
//! duplicate `keycaps.rs`'s own layout entirely. This widget instead wraps
//! an ordinary composed `content: Element` (built once, in
//! [`shortcut_field_styled`], from `container`/`keycaps_styled`/`text` —
//! reusing every existing themed primitive) and adds exactly the extra
//! event handling a plain composition can't offer on its own: capturing
//! `Event::Keyboard` regardless of where the pointer is, and detecting a
//! press that lands outside its own bounds (`components::popover`'s
//! "outside press" convention, not iced's hover model). This is the same
//! wrapper shape `iced_widget::mouse_area` itself uses (delegate `layout`/
//! `draw`/`operate`/`mouse_interaction` straight to `content`, add own
//! logic only in `update`) and the one `components::glass_item` already
//! uses in this crate for the same reason (wrap arbitrary content, add
//! behavior around it) — see both for the precedent.
//!
//! ## Capture state machine
//!
//! `recording` is caller-owned (a controlled prop, like `Popover::open`'s
//! `is_open`) — a click when *not* recording publishes `on_start` and does
//! nothing else; every capture decision below only ever runs while
//! `recording` is `true`:
//!
//! - The first non-modifier `KeyPressed` completes the capture: its
//!   `modifiers` field (already reflecting every modifier held at the
//!   moment of that very press — no separate `ModifiersChanged` tracking
//!   needed) plus [`hyprland_key_name`]'s mapping of the pressed key builds
//!   a [`Shortcut::from_capture`], published via `on_captured`.
//! - A modifier key (`Super`/`Control`/`Alt`/`Shift`) pressed *alone* (nothing
//!   else held at the moment of that press) arms [`ShortcutFieldState::
//!   pending_tap`]; releasing that exact same modifier/side while still
//!   armed completes the "modifier-alone tap" capture (`Shortcut::
//!   from_capture` with `key` set to that modifier's own side spelling,
//!   e.g. `SUPER_L` — see `Shortcut::from_capture`'s doc for why this is the
//!   same constructor, not a separate one). Pressing *any* other key while
//!   armed disarms it (that press either completes an ordinary combo, in
//!   the branch above, or is itself a second modifier, which also disarms —
//!   only a *single* modifier tap is a capture).
//! - A *bare* `Escape` (no modifier held) publishes `on_cancel`; a bare
//!   `Backspace` publishes `on_clear`. Both end this recording session the
//!   same way a completed capture does — the caller's handler for either is
//!   expected to also flip `recording` back to `false`, exactly like
//!   `on_captured`'s. Either key held *with* a modifier (`SUPER + Escape`,
//!   `CTRL + BackSpace`…) is a real, capturable Hyprland combo instead — it
//!   falls through to the ordinary capture branch below, via
//!   [`hyprland_key_name`]'s `Escape`/`BackSpace` mapping, exactly like any
//!   other completing key.
//! - A key-repeat event (`repeat: true` — held-down auto-repeat) is ignored
//!   outright: a fresh combo is only ever read from the initial, non-repeat
//!   press.
//! - A press landing outside this widget's own bounds publishes `on_cancel` —
//!   "click elsewhere cancels", independent of what element the click
//!   actually landed on (this widget's `update` runs for every event
//!   regardless, the same dispatch property `primitives::stepped_slider`'s
//!   module doc already documents and relies on for its own
//!   click-elsewhere-unfocuses behavior). It is checked before the
//!   `is_event_captured()` early return, so a widget earlier in the tree
//!   that captured the same press (a button, a header) still ends the
//!   session, and the press is left uncaptured so it still reaches its own
//!   target: clicking a second field starts that one in the same click.
//!   Both messages then come from one press, in tree order — a field
//!   *above* this one publishes its `on_start` before this field's
//!   `on_cancel`. A caller with several fields should make `on_cancel` name
//!   its field and ignore it once another field is the recording one. A
//!   press inside an open overlay (a `pick_list` menu) never reaches the
//!   base tree in iced 0.14, so it doesn't cancel.
//!
//! ## Keyboard-shortcuts inhibitor
//!
//! `draw()` calls `internal::shortcuts_inhibit::sync(id, recording)` once
//! per frame, passing this field's own stable [`ShortcutFieldState::id`]
//! alongside its current `recording` prop, so Hyprland's own binds stop
//! intercepting `SUPER + …` while *this* field is recording, wherever the
//! `zwp_keyboard_shortcuts_inhibit_manager_v1` protocol is available. The
//! `id` matters once more than one `shortcut_field` is mounted: `sync`
//! aggregates every field's own last-reported `recording` value across all
//! of them (see that function's doc) rather than reacting to any single
//! field's value changing in isolation — otherwise, with one field
//! recording and others idle, their `draw()` calls landing in the same
//! frame would create and destroy the inhibitor repeatedly instead of just
//! once. See `shortcuts_inhibit`'s module doc for exactly how it degrades
//! (silently) when the protocol isn't available, and for why a bind
//! flagged to bypass inhibitors always still wins regardless.

use iced::advanced::widget::{self, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Shell};
use iced::keyboard::key::{self, Physical};
use iced::keyboard::{self, Key, Location, Modifiers as IcedModifiers};
use iced::touch;
use iced::widget::{container, text};
use iced::{Element, Event, Length, Rectangle, Size};

use crate::internal::shortcuts_inhibit;
use crate::shortcut::{KeyLabels, ModifierKey, Modifiers as ShortcutModifiers, Shortcut};
use crate::theme::HyprnuxTheme;

use super::keycaps::{keycaps_styled, keycaps_styled_disabled, KeycapsStyle};

/// `shortcut_field` at [`KeycapsStyle::default`] — see
/// [`shortcut_field_styled`] for every parameter's meaning.
#[allow(clippy::too_many_arguments)]
pub fn shortcut_field<'a, Message: Clone + 'a>(
    value: Option<&Shortcut>,
    recording: bool,
    labels: &KeyLabels,
    placeholder: &str,
    on_start: Message,
    on_captured: impl Fn(Shortcut) -> Message + 'a,
    on_cancel: Message,
    on_clear: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    shortcut_field_styled(
        value,
        recording,
        labels,
        placeholder,
        KeycapsStyle::default(),
        on_start,
        on_captured,
        on_cancel,
        on_clear,
        theme,
    )
}

/// An editable Hyprland-bind field. `value` is `None` for "not yet
/// assigned" (renders `placeholder`, the same as an empty `text_field`);
/// `placeholder` is also what a recording session shows in place of the
/// keycaps it's about to replace — this crate has no i18n of its own (see
/// `shortcut::KeyLabels`'s doc), so both the idle-empty and
/// recording-in-progress text come from this one caller-supplied string
/// (e.g. « Tapez un raccourci… »), not two.
///
/// `recording` is a controlled prop, like `Popover::open`'s `is_open` — see
/// the module doc's "Capture state machine" section for the full contract
/// of `on_start`/`on_captured`/`on_cancel`/`on_clear`.
#[allow(clippy::too_many_arguments)]
pub fn shortcut_field_styled<'a, Message: Clone + 'a>(
    value: Option<&Shortcut>,
    recording: bool,
    labels: &KeyLabels,
    placeholder: &str,
    style: KeycapsStyle,
    on_start: Message,
    on_captured: impl Fn(Shortcut) -> Message + 'a,
    on_cancel: Message,
    on_clear: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content = field_frame(
        field_content(value, recording, labels, placeholder, style, theme),
        if recording {
            iced::widget::text_input::Status::Focused { is_hovered: false }
        } else {
            iced::widget::text_input::Status::Active
        },
        theme,
    );

    let field = ShortcutFieldWidget {
        content,
        recording,
        on_start: Some(on_start.clone()),
        on_captured: Box::new(on_captured),
        on_cancel: Some(on_cancel),
        on_clear: Some(on_clear),
    };
    // A Tab stop; Enter or Space starts recording. While it
    // records, the field takes every key first, so the focus stays on it
    // and the next Tab after the capture goes on from here.
    crate::components::focus::focusable(
        field,
        Some(on_start),
        theme.radii_for(crate::theme::SurfaceLevel::Regular),
        theme,
    )
}

/// `shortcut_field_disabled` at [`KeycapsStyle::default`] — see
/// [`shortcut_field_disabled_styled`].
pub fn shortcut_field_disabled<'a, Message: 'a>(
    value: Option<&Shortcut>,
    labels: &KeyLabels,
    placeholder: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    shortcut_field_disabled_styled(value, labels, placeholder, KeycapsStyle::default(), theme)
}

/// A visually disabled [`shortcut_field_styled`]: the same frame at
/// `text_input::Status::Disabled` (dimmed fill, `border_subtle`) around
/// dimmed keycaps (`value` is `Some`) or `placeholder` in the placeholder ink
/// (`None`). A plain composed element, deliberately not a
/// [`ShortcutFieldWidget`]: it takes no events, never captures the keyboard,
/// never touches `shortcuts_inhibit`, and is not a Tab stop. `Message` needs
/// no bound — nothing is ever published.
pub fn shortcut_field_disabled_styled<'a, Message: 'a>(
    value: Option<&Shortcut>,
    labels: &KeyLabels,
    placeholder: &str,
    style: KeycapsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let content: Element<'a, Message> = match value {
        Some(shortcut) => keycaps_styled_disabled(shortcut, labels, style, theme),
        None => placeholder_text(placeholder, theme),
    };
    field_frame(content, iced::widget::text_input::Status::Disabled, theme)
}

/// The frame's inner content — keycaps for a settled value, `placeholder`
/// text otherwise (empty value, or a recording session in progress, which
/// always shows `placeholder` regardless of what `value` holds —
/// see [`shortcut_field_styled`]'s doc).
fn field_content<'a, Message: 'a>(
    value: Option<&Shortcut>,
    recording: bool,
    labels: &KeyLabels,
    placeholder: &str,
    style: KeycapsStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if !recording {
        if let Some(shortcut) = value {
            return keycaps_styled(shortcut, labels, style, theme);
        }
    }

    placeholder_text(placeholder, theme)
}

/// The placeholder line — shared by the live and disabled fields.
fn placeholder_text<'a, Message: 'a>(
    placeholder: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    text(placeholder.to_string())
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .style(theme.text_style(theme.placeholder_ink()))
        .into()
}

/// Wraps `content` in the same single-frame look
/// `primitives::text_field`/`pick_list`'s trigger use
/// (`HyprnuxTheme::input_style`, `Status::Focused` while `recording` —
/// giving the "accent ring" the requirements ask for, for free, since
/// `border_focus` is already this theme's one focus-ring color; `Disabled`
/// for the inert [`shortcut_field_disabled_styled`]) at a fixed
/// `sizing().input_height`, matching `primitives::input::fixed_height`.
fn field_frame<'a, Message: 'a>(
    content: Element<'a, Message>,
    status: iced::widget::text_input::Status,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style_fn = theme.input_style(false);
    // `input_style`'s returned closure ignores its own `&Theme` argument
    // (every field it reads comes from `HyprnuxTheme`, captured already —
    // see `stepped_slider`'s identical `placeholder_theme` note), so any
    // `iced::Theme` value here is a placeholder never actually read.
    let resolved = style_fn(&iced::Theme::Light, status);

    // Hugs its keycaps (a shortcut is a few keys, not a text line) or its
    // placeholder, which keeps an empty field a wide enough target; a
    // caller's row puts it at the trailing edge.
    container(content)
        .padding(theme.spacing().xs)
        .width(Length::Shrink)
        .height(Length::Fixed(theme.sizing().input_height))
        .align_y(iced::Alignment::Center)
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(resolved.background),
            border: resolved.border,
            ..Default::default()
        })
        .into()
}

/// Per-instance state carried in the real `widget::Tree` (not the app's own
/// state — nothing about an in-progress modifier tap is meaningful to a
/// caller, only the finished [`Shortcut`] `on_captured` publishes is). See
/// the module doc's "Capture state machine" section.
///
/// Neither `Copy` nor `Default`: [`Self::id`] must be a genuinely fresh
/// [`shortcuts_inhibit::FieldId`] per instance (see [`Self::new`]) and
/// [`Self`] has a [`Drop`] impl — Rust disallows `Copy` on any type that
/// implements `Drop`.
#[derive(Debug)]
struct ShortcutFieldState {
    /// This field's key into `internal::shortcuts_inhibit`'s per-field
    /// recording set — see the module doc's "Keyboard-shortcuts inhibitor"
    /// section and `shortcuts_inhibit::sync`'s doc for why several
    /// `shortcut_field`s need a stable per-instance id at all (without
    /// one, the inhibitor would be created and destroyed over and over).
    /// Assigned once, in
    /// [`Self::new`]; removed from that set by [`Drop`] below.
    id: shortcuts_inhibit::FieldId,
    /// Armed by a modifier's own `KeyPressed` while it's the only key held;
    /// disarmed by any other key press. A matching `KeyReleased` while
    /// still armed completes a modifier-alone tap.
    pending_tap: Option<(ModifierKey, Location)>,
}

impl ShortcutFieldState {
    /// Assigns a fresh [`shortcuts_inhibit::FieldId`] — called exactly once
    /// per field instance, from [`ShortcutFieldWidget::state`], which
    /// `widget::Tree` itself only calls when this widget's state doesn't
    /// already exist at its tree position (a first mount, or a full rebuild
    /// after a structural tree change) — never on every frame.
    fn new() -> Self {
        Self {
            id: shortcuts_inhibit::FieldId::next(),
            pending_tap: None,
        }
    }
}

impl Drop for ShortcutFieldState {
    /// Removes [`Self::id`] from `shortcuts_inhibit`'s recording set (see
    /// [`shortcuts_inhibit::forget`]'s doc). Runs whenever this field's
    /// `widget::Tree` node is dropped — the field left the tree (e.g. a
    /// page change) possibly while still `recording`, with no guarantee a
    /// final `sync(id, false)` call ever happens first — so without this,
    /// the inhibitor it asked for could outlive it.
    fn drop(&mut self) {
        shortcuts_inhibit::forget(self.id);
    }
}

struct ShortcutFieldWidget<'a, Message> {
    content: Element<'a, Message>,
    recording: bool,
    on_start: Option<Message>,
    on_captured: Box<dyn Fn(Shortcut) -> Message + 'a>,
    on_cancel: Option<Message>,
    on_clear: Option<Message>,
}

impl<'a, Message: Clone + 'a> Widget<Message, iced::Theme, iced::Renderer>
    for ShortcutFieldWidget<'a, Message>
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<ShortcutFieldState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(ShortcutFieldState::new())
    }

    fn children(&self) -> Vec<widget::Tree> {
        vec![widget::Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut widget::Tree) {
        tree.diff_children(std::slice::from_ref(&self.content.as_widget()));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut widget::Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut widget::Tree,
        layout: layout::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &widget::Tree,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !self.recording && cursor.is_over(layout.bounds()) {
            return mouse::Interaction::Pointer;
        }
        self.content.as_widget().mouse_interaction(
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
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // See the module doc's "Keyboard-shortcuts inhibitor" section —
        // same "side effect from an otherwise-`&self` `draw()`, via a
        // `thread_local!` registry, not `Tree` state" shape
        // `components::glass_item`'s own `draw()` already relies on in this
        // crate. `tree` is this widget's own node (not `tree.children[0]`,
        // `content`'s) — see [`ShortcutFieldState`] for why this field's id
        // lives there.
        let state: &ShortcutFieldState = tree.state.downcast_ref();
        shortcuts_inhibit::sync(state.id, self.recording);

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

    fn update(
        &mut self,
        tree: &mut widget::Tree,
        event: &Event,
        layout: layout::Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let pressed = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. })
        );

        // An outside press cancels even if something already captured it,
        // and stays uncaptured — see the module doc's state machine.
        if self.recording && pressed && !cursor.is_over(bounds) {
            let state: &mut ShortcutFieldState = tree.state.downcast_mut();
            state.pending_tap = None;
            if let Some(message) = self.on_cancel.clone() {
                shell.publish(message);
            }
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

        match event {
            _ if pressed => {
                if cursor.is_over(bounds) {
                    if !self.recording {
                        if let Some(message) = self.on_start.clone() {
                            shell.publish(message);
                        }
                    }
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                location,
                modifiers,
                repeat,
                ..
            }) if self.recording => {
                shell.capture_event();
                if *repeat {
                    return;
                }
                let state: &mut ShortcutFieldState = tree.state.downcast_mut();

                match key {
                    // Only a *bare* Escape/Backspace (no modifier held) ends
                    // the session — a modified one (`SUPER + Escape`, `CTRL +
                    // BackSpace`…) is a real, capturable Hyprland combo, and
                    // `named_key_name` maps both for exactly that case. Without
                    // this guard every combo ending in either key would be
                    // swallowed as cancel/clear instead of ever reaching
                    // `build_capture`, silently dropping whatever modifiers
                    // were held.
                    Key::Named(keyboard::key::Named::Escape) if modifiers.is_empty() => {
                        state.pending_tap = None;
                        if let Some(message) = self.on_cancel.clone() {
                            shell.publish(message);
                        }
                    }
                    Key::Named(keyboard::key::Named::Backspace) if modifiers.is_empty() => {
                        state.pending_tap = None;
                        if let Some(message) = self.on_clear.clone() {
                            shell.publish(message);
                        }
                    }
                    _ => {
                        if let Some(modifier) = modifier_key_of(key) {
                            state.pending_tap = (state.pending_tap.is_none()
                                && *modifiers == single_modifier_flags(modifier))
                            .then_some((modifier, *location));
                        } else {
                            state.pending_tap = None;
                            let shortcut = build_capture(*modifiers, key, *physical_key);
                            shell.publish((self.on_captured)(shortcut));
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, location, .. })
                if self.recording =>
            {
                shell.capture_event();
                let state: &mut ShortcutFieldState = tree.state.downcast_mut();
                if let (Some(modifier), Some((pending_modifier, pending_location))) =
                    (modifier_key_of(key), state.pending_tap)
                {
                    if modifier == pending_modifier && *location == pending_location {
                        state.pending_tap = None;
                        let shortcut = build_modifier_tap(modifier, *location);
                        shell.publish((self.on_captured)(shortcut));
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'a, Message: Clone + 'a> From<ShortcutFieldWidget<'a, Message>> for Element<'a, Message> {
    fn from(widget: ShortcutFieldWidget<'a, Message>) -> Self {
        Element::new(widget)
    }
}

/// `Some(modifier)` for exactly the four bind modifiers this crate's
/// [`ModifierKey`] models (`Meta` is treated as an alias for `Super` — same
/// "legacy name for the same key" the `key::Named::Meta` doc comment itself
/// gives). Everything else (including `AltGraph`, `CapsLock`, `Fn` — real
/// keys, just not ones Hyprland's own `SUPER, CTRL, ALT, SHIFT` bind
/// modifiers cover) is `None`, so it's captured as an ordinary completing
/// key rather than tracked for the modifier-tap state machine.
fn modifier_key_of(key: &Key) -> Option<ModifierKey> {
    match key {
        Key::Named(keyboard::key::Named::Super | keyboard::key::Named::Meta) => {
            Some(ModifierKey::Super)
        }
        Key::Named(keyboard::key::Named::Control) => Some(ModifierKey::Ctrl),
        Key::Named(keyboard::key::Named::Alt) => Some(ModifierKey::Alt),
        Key::Named(keyboard::key::Named::Shift) => Some(ModifierKey::Shift),
        _ => None,
    }
}

/// The exact [`IcedModifiers`] bit a `KeyPressed` event carries when
/// *only* `modifier` is held — what arms [`ShortcutFieldState::
/// pending_tap`] (see [`modifier_key_of`]'s caller).
fn single_modifier_flags(modifier: ModifierKey) -> IcedModifiers {
    match modifier {
        ModifierKey::Super => IcedModifiers::LOGO,
        ModifierKey::Ctrl => IcedModifiers::CTRL,
        ModifierKey::Alt => IcedModifiers::ALT,
        ModifierKey::Shift => IcedModifiers::SHIFT,
    }
}

/// Builds a captured [`Shortcut`] for an ordinary (non-tap) combo — every
/// modifier `iced_mods` reports held, plus [`hyprland_key_name`]'s mapping
/// of the completing key.
fn build_capture(iced_mods: IcedModifiers, key: &Key, physical: Physical) -> Shortcut {
    let modifiers = ShortcutModifiers {
        super_: iced_mods.logo(),
        ctrl: iced_mods.control(),
        alt: iced_mods.alt(),
        shift: iced_mods.shift(),
    };
    Shortcut::from_capture(modifiers, hyprland_key_name(key, physical))
}

/// Builds the modifier-alone-tap spelling — see `Shortcut::from_capture`'s
/// doc ("SUPER + SUPER_L").
fn build_modifier_tap(modifier: ModifierKey, location: Location) -> Shortcut {
    let modifiers = match modifier {
        ModifierKey::Super => ShortcutModifiers {
            super_: true,
            ..Default::default()
        },
        ModifierKey::Ctrl => ShortcutModifiers {
            ctrl: true,
            ..Default::default()
        },
        ModifierKey::Alt => ShortcutModifiers {
            alt: true,
            ..Default::default()
        },
        ModifierKey::Shift => ShortcutModifiers {
            shift: true,
            ..Default::default()
        },
    };
    Shortcut::from_capture(modifiers, modifier_side_name(modifier, location))
}

/// The side-spelled modifier name a modifier-alone tap completes with —
/// `SUPER_L`/`SUPER_R`, `CTRL_L`/`CTRL_R`, etc. `Location::Right` is the
/// only side iced/winit ever reports distinctly; every other `Location`
/// (`Standard`, `Numpad` — neither of which a bare modifier key actually
/// reports in practice) defaults to `_L`, the common single-key-per-side
/// convention every one of these four modifiers otherwise follows.
fn modifier_side_name(modifier: ModifierKey, location: Location) -> String {
    let base = match modifier {
        ModifierKey::Super => "SUPER",
        ModifierKey::Ctrl => "CTRL",
        ModifierKey::Alt => "ALT",
        ModifierKey::Shift => "SHIFT",
    };
    let side = if location == Location::Right {
        "R"
    } else {
        "L"
    };
    format!("{base}_{side}")
}

/// Maps an iced logical/physical key pair to the exact text Hyprland's own
/// bind grammar expects for a freshly captured key — the non-modifier
/// counterpart to [`modifier_side_name`]. The exact named-key/media-key
/// list is [`named_key_name`]'s; anything else falls back to `physical`'s
/// own code (see [`physical_fallback`]).
///
/// - A single-character [`Key::Character`] (a letter, digit, or symbol the
///   layout produced) is upper-cased when it's an ASCII letter (Hyprland's
///   own convention — its keysym lookup is case-insensitive, but every
///   existing bind file and [`Shortcut::from_capture`] test in this crate
///   spells letters uppercase) and left exactly as produced otherwise
///   (digits, symbols).
/// - A [`Key::Named`] maps through [`named_key_name`] — the named keys a
///   bind needs, common XF86 media keys, and (via that function's own doc) every
///   `F1`.."F35"` function key.
/// - [`Key::Unidentified`], or a [`Key::Named`] this crate doesn't map,
///   falls back to `physical`'s own code.
/// - Before the last two: a key of [`LAYOUT_DEPENDENT_CODES`] that didn't
///   give an ASCII letter is `code:NN`.
pub(crate) fn hyprland_key_name(key: &Key, physical: Physical) -> String {
    // A keypad key binds by its code whatever it gives: `1` or
    // `End` with NumLock on or off, `Return` for its Enter, `+` for its
    // plus. Bound by that name, the shortcut would fire on the main block's
    // key instead (or never, for a digit in AZERTY).
    if let Physical::Code(code) = physical {
        if let Some(keycode) = keypad_code(code) {
            return format!("code:{keycode}");
        }
    }
    // An ASCII letter keeps its name, whatever key gives it (AZERTY's M
    // sits on QWERTY's `;`): Hyprland matches a named bind against the
    // first layout's unshifted symbol, so SUPER + M fires on that key, and
    // Settings' conflict check, which compares shortcuts as text, sees it
    // clash with an existing SUPER + M. Any other key of the main block
    // binds by its physical code: its symbol depends on the layout
    // (`&` for the 1 key in AZERTY).
    let letter =
        matches!(key, Key::Character(s) if single_char(s).is_some_and(|c| c.is_ascii_alphabetic()));
    if !letter {
        if let Physical::Code(code) = physical {
            if let Some(keycode) = layout_dependent_code(code) {
                return format!("code:{keycode}");
            }
        }
    }
    match key {
        Key::Character(s) => match single_char(s) {
            Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string(),
            Some(c) => c.to_string(),
            None => s.to_string(),
        },
        Key::Named(named) => named_key_name(*named).unwrap_or_else(|| physical_fallback(physical)),
        Key::Unidentified => physical_fallback(physical),
    }
}

/// The main-block keys that aren't letters, with their xkb keycode (evdev
/// code + 8): the digit row, `-` `=` `[` `]` `;` `'` `` ` `` `\\` `,` `.`
/// `/` and the extra ISO key (`<` in AZERTY). Their symbol depends on the
/// layout, so a shortcut binds them by code, `code:NN`; the same
/// set as hyprnux-keylabels' `LAYOUT_DEPENDENT_CODES`, which Settings checks
/// against this one. [`key::Code`] comes from the evdev scancode, so it
/// names the physical key whatever the layout.
pub const LAYOUT_DEPENDENT_CODES: [(key::Code, u32); 22] = [
    (key::Code::Digit1, 10),
    (key::Code::Digit2, 11),
    (key::Code::Digit3, 12),
    (key::Code::Digit4, 13),
    (key::Code::Digit5, 14),
    (key::Code::Digit6, 15),
    (key::Code::Digit7, 16),
    (key::Code::Digit8, 17),
    (key::Code::Digit9, 18),
    (key::Code::Digit0, 19),
    (key::Code::Minus, 20),
    (key::Code::Equal, 21),
    (key::Code::BracketLeft, 34),
    (key::Code::BracketRight, 35),
    (key::Code::Semicolon, 47),
    (key::Code::Quote, 48),
    (key::Code::Backquote, 49),
    (key::Code::Backslash, 51),
    (key::Code::Comma, 59),
    (key::Code::Period, 60),
    (key::Code::Slash, 61),
    (key::Code::IntlBackslash, 94),
];

/// `code`'s xkb keycode when it is one of [`LAYOUT_DEPENDENT_CODES`].
pub fn layout_dependent_code(code: key::Code) -> Option<u32> {
    LAYOUT_DEPENDENT_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, keycode)| *keycode)
}

/// The keypad's keys with their xkb keycode (evdev code + 8): a shortcut
/// binds them by code, `code:NN`, so it tells them from the main block's
/// keys they print like. The same codes as hyprnux-keylabels'
/// `KeypadKey::ALL`, which Settings checks against this table.
pub const KEYPAD_CODES: [(key::Code, u32); 18] = [
    (key::Code::Numpad0, 90),
    (key::Code::Numpad1, 87),
    (key::Code::Numpad2, 88),
    (key::Code::Numpad3, 89),
    (key::Code::Numpad4, 83),
    (key::Code::Numpad5, 84),
    (key::Code::Numpad6, 85),
    (key::Code::Numpad7, 79),
    (key::Code::Numpad8, 80),
    (key::Code::Numpad9, 81),
    (key::Code::NumpadDecimal, 91),
    (key::Code::NumpadAdd, 86),
    (key::Code::NumpadSubtract, 82),
    (key::Code::NumpadMultiply, 63),
    (key::Code::NumpadDivide, 106),
    (key::Code::NumpadEnter, 104),
    (key::Code::NumpadEqual, 125),
    (key::Code::NumpadComma, 129),
];

/// `code`'s xkb keycode when it is one of [`KEYPAD_CODES`].
pub fn keypad_code(code: key::Code) -> Option<u32> {
    KEYPAD_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, keycode)| *keycode)
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let c = chars.next()?;
    chars.next().is_none().then_some(c)
}

/// The required named-key list (XKB keysym spellings), a representative
/// set of `XF86*` media keys, and every function key (`F1`.."F35"`, via
/// iced's own `Debug` spelling — see below) — `None` for anything else,
/// which [`hyprland_key_name`] then routes to [`physical_fallback`].
fn named_key_name(named: keyboard::key::Named) -> Option<String> {
    use keyboard::key::Named;

    let mapped = match named {
        Named::Enter => Some("Return"),
        Named::Tab => Some("Tab"),
        Named::Space => Some("space"),
        Named::Escape => Some("Escape"),
        Named::Backspace => Some("BackSpace"),
        Named::Delete => Some("Delete"),
        Named::ArrowLeft => Some("Left"),
        Named::ArrowRight => Some("Right"),
        Named::ArrowUp => Some("Up"),
        Named::ArrowDown => Some("Down"),
        Named::Home => Some("Home"),
        Named::End => Some("End"),
        Named::PageUp => Some("Prior"),
        Named::PageDown => Some("Next"),
        Named::PrintScreen => Some("Print"),
        Named::Insert => Some("Insert"),
        Named::CapsLock => Some("Caps_Lock"),
        Named::NumLock => Some("Num_Lock"),
        Named::ScrollLock => Some("Scroll_Lock"),
        Named::Pause => Some("Pause"),
        Named::ContextMenu => Some("Menu"),
        Named::AudioVolumeUp => Some("XF86AudioRaiseVolume"),
        Named::AudioVolumeDown => Some("XF86AudioLowerVolume"),
        Named::AudioVolumeMute => Some("XF86AudioMute"),
        Named::BrightnessUp => Some("XF86MonBrightnessUp"),
        Named::BrightnessDown => Some("XF86MonBrightnessDown"),
        Named::MediaPlay | Named::MediaPlayPause => Some("XF86AudioPlay"),
        Named::MediaPause => Some("XF86AudioPause"),
        Named::MediaStop => Some("XF86AudioStop"),
        Named::MediaTrackNext => Some("XF86AudioNext"),
        Named::MediaTrackPrevious => Some("XF86AudioPrev"),
        _ => None,
    };
    if let Some(name) = mapped {
        return Some(name.to_string());
    }

    // Function keys: iced's own `Named::F1`.."F35"` variants `Debug`-format
    // to exactly "F1".."F35"` — the same spelling Hyprland expects — so
    // this reuses that derived `Debug` output instead of 35 near-identical
    // match arms. Guarded by `is_function_key_name` so nothing else this
    // match didn't already recognize is misread as one.
    let debug = format!("{named:?}");
    is_function_key_name(&debug).then_some(debug)
}

fn is_function_key_name(s: &str) -> bool {
    s.strip_prefix('F')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// The last-resort spelling for a key with no Hyprland name at all: `code:
/// NN` from the physical keycode iced/winit couldn't map to a named
/// [`key::Code`] (`Physical::Unidentified(NativeCode::Xkb(code))` — the
/// only `NativeCode` variant this crate's Linux/Wayland target ever
/// produces). An *identified* [`Physical::Code`] with no logical-key
/// mapping above it (rare — every letter/digit/named/media key in
/// practice already resolves through [`hyprland_key_name`]'s other
/// branches) has no numeric code of its own to fall back to (`key::Code`
/// is a symbolic enum, not a keycode), so it degrades to the same `code:0`
/// placeholder as a fully unidentified key — a known limitation, not a
/// silent correctness bug: no key in the supported named/media set hits it.
fn physical_fallback(physical: Physical) -> String {
    match physical {
        Physical::Unidentified(key::NativeCode::Xkb(code)) => format!("code:{code}"),
        _ => "code:0".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::test_support::{key, Harness};
    use iced::keyboard::key::Named;
    use iced::keyboard::key::{Code, NativeCode};

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Start,
        Captured(String),
        Cancel,
        Clear,
    }

    fn field(recording: bool, theme: &HyprnuxTheme) -> Element<'static, Msg> {
        shortcut_field(
            None,
            recording,
            &KeyLabels::default(),
            "Type a shortcut",
            Msg::Start,
            |shortcut| Msg::Captured(format!("{shortcut:?}")),
            Msg::Cancel,
            Msg::Clear,
            theme,
        )
    }

    /// The field is a Tab stop and Enter starts recording; while
    /// it records, it takes the keys (Enter included) and keeps the focus,
    /// so the next Tab goes on from it.
    #[test]
    fn the_field_records_from_the_keyboard_and_keeps_the_focus() {
        let theme = HyprnuxTheme::new(true);
        let mut harness = Harness::new(field(false, &theme));
        assert_eq!(harness.stops(), 1);
        harness.operate(&mut crate::components::focus::FocusIndex::new(0));
        assert_eq!(harness.press(key(Named::Enter)), [Msg::Start]);

        harness.rebuild(field(true, &theme));
        assert!(harness.focused());
        let typed = harness.press(key(Named::Enter));
        assert!(
            matches!(typed.as_slice(), [Msg::Captured(_)]),
            "Enter is captured as a key: {typed:?}"
        );
        assert_eq!(harness.press(key(Named::Escape)), [Msg::Cancel]);
        assert!(harness.focused(), "the focus stays on the field");
    }

    #[test]
    fn disabled_shortcut_field_builds_in_every_keycaps_style() {
        let theme = HyprnuxTheme::new(true);
        let labels = KeyLabels::default();
        let shortcut = Shortcut::parse("SUPER+Q");
        for style in [
            KeycapsStyle::Outlined,
            KeycapsStyle::Raised,
            KeycapsStyle::Inline,
        ] {
            let _: Element<'_, ()> =
                shortcut_field_disabled_styled(Some(&shortcut), &labels, "…", style, &theme);
        }
        let _: Element<'_, ()> = shortcut_field_disabled(None, &labels, "…", &theme);
    }

    fn character(s: &str) -> Key {
        Key::Character(s.into())
    }

    // -- Key mapping: letters/digits --

    #[test]
    fn letters_are_upper_cased() {
        assert_eq!(
            hyprland_key_name(&character("t"), Physical::Code(Code::KeyT)),
            "T"
        );
        assert_eq!(
            hyprland_key_name(&character("T"), Physical::Code(Code::KeyT)),
            "T"
        );
    }

    #[test]
    fn digits_bind_by_code() {
        assert_eq!(
            hyprland_key_name(&character("5"), Physical::Code(Code::Digit5)),
            "code:14"
        );
    }

    /// Every layout-dependent key binds by its code, whatever the
    /// layout made of it.
    #[test]
    fn layout_dependent_keys_bind_by_code_whatever_the_layout() {
        for (code, keycode) in LAYOUT_DEPENDENT_CODES {
            assert_eq!(
                hyprland_key_name(&character("?"), Physical::Code(code)),
                format!("code:{keycode}"),
                "{code:?}"
            );
        }
        // AZERTY: the 1 key gives `&`, the extra ISO key `<`.
        assert_eq!(
            hyprland_key_name(&character("&"), Physical::Code(Code::Digit1)),
            "code:10"
        );
        assert_eq!(
            hyprland_key_name(&character("<"), Physical::Code(Code::IntlBackslash)),
            "code:94"
        );
        // US: `-` on Minus.
        assert_eq!(
            hyprland_key_name(&character("-"), Physical::Code(Code::Minus)),
            "code:20"
        );
    }

    /// A table key that gives an ASCII letter keeps the letter (AZERTY's M
    /// on Semicolon), so a text compare still sees it clash with SUPER + M;
    /// a non-ASCII letter (AZERTY's ù on Quote) binds by code.
    #[test]
    fn a_table_key_giving_an_ascii_letter_keeps_the_letter() {
        assert_eq!(
            hyprland_key_name(&character("m"), Physical::Code(Code::Semicolon)),
            "M"
        );
        assert_eq!(
            hyprland_key_name(&character("ù"), Physical::Code(Code::Quote)),
            "code:48"
        );
    }

    /// Letters and named keys keep their names, in any layout: AZERTY's A
    /// sits on QWERTY's Q key.
    #[test]
    fn letters_and_named_keys_keep_their_names() {
        assert_eq!(
            hyprland_key_name(&character("a"), Physical::Code(Code::KeyQ)),
            "A"
        );
        assert_eq!(
            hyprland_key_name(
                &Key::Named(keyboard::key::Named::Enter),
                Physical::Code(Code::Enter)
            ),
            "Return"
        );
        assert_eq!(layout_dependent_code(Code::KeyA), None);
        assert_eq!(layout_dependent_code(Code::Numpad1), None);
    }

    /// Every keypad key binds by its code, whatever it gave: its
    /// digit or operator, the navigation key it is with NumLock off, its
    /// Enter's `Return`.
    #[test]
    fn keypad_keys_bind_by_code_whatever_they_give() {
        use keyboard::key::Named;
        for (code, keycode) in KEYPAD_CODES {
            for key in [
                character("1"),
                character("+"),
                character("*"),
                Key::Named(Named::End),
                Key::Named(Named::Enter),
                Key::Unidentified,
            ] {
                assert_eq!(
                    hyprland_key_name(&key, Physical::Code(code)),
                    format!("code:{keycode}"),
                    "{code:?} giving {key:?}"
                );
            }
        }
        assert_eq!(keypad_code(Code::Numpad1), Some(87));
        assert_eq!(keypad_code(Code::NumpadEnter), Some(104));
        assert_eq!(keypad_code(Code::Digit1), None);
        assert_eq!(keypad_code(Code::Enter), None);
    }

    /// The keypad table holds 18 distinct keys and codes, none of them a
    /// main-block key of [`LAYOUT_DEPENDENT_CODES`].
    #[test]
    fn keypad_codes_are_distinct_from_the_main_block() {
        let mut codes: Vec<u32> = KEYPAD_CODES.iter().map(|&(_, n)| n).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), KEYPAD_CODES.len());
        for (code, keycode) in KEYPAD_CODES {
            assert_eq!(layout_dependent_code(code), None, "{code:?}");
            assert!(
                LAYOUT_DEPENDENT_CODES.iter().all(|&(_, n)| n != keycode),
                "{keycode}"
            );
        }
    }

    #[test]
    fn multi_char_text_is_kept_verbatim() {
        // Dead-key/IME composition edge case — not expected in practice for
        // a keybind, but must not panic or silently truncate.
        assert_eq!(
            hyprland_key_name(&character("ab"), Physical::Code(Code::KeyA)),
            "ab"
        );
    }

    // -- Key mapping: named keys --

    #[test]
    fn named_keys_map_to_hyprland_spellings() {
        let cases = [
            (Key::Named(keyboard::key::Named::Enter), "Return"),
            (Key::Named(keyboard::key::Named::Space), "space"),
            (Key::Named(keyboard::key::Named::Tab), "Tab"),
            (Key::Named(keyboard::key::Named::Escape), "Escape"),
            (Key::Named(keyboard::key::Named::Backspace), "BackSpace"),
            (Key::Named(keyboard::key::Named::Delete), "Delete"),
            (Key::Named(keyboard::key::Named::ArrowLeft), "Left"),
            (Key::Named(keyboard::key::Named::ArrowRight), "Right"),
            (Key::Named(keyboard::key::Named::ArrowUp), "Up"),
            (Key::Named(keyboard::key::Named::ArrowDown), "Down"),
            (Key::Named(keyboard::key::Named::Home), "Home"),
            (Key::Named(keyboard::key::Named::End), "End"),
            (Key::Named(keyboard::key::Named::PageUp), "Prior"),
            (Key::Named(keyboard::key::Named::PageDown), "Next"),
            (Key::Named(keyboard::key::Named::PrintScreen), "Print"),
        ];
        for (key, expected) in cases {
            assert_eq!(
                hyprland_key_name(&key, Physical::Unidentified(NativeCode::Unidentified)),
                expected,
                "key: {key:?}"
            );
        }
    }

    #[test]
    fn function_keys_map_via_debug_spelling() {
        for (named, expected) in [
            (keyboard::key::Named::F1, "F1"),
            (keyboard::key::Named::F12, "F12"),
            (keyboard::key::Named::F24, "F24"),
        ] {
            assert_eq!(
                hyprland_key_name(
                    &Key::Named(named),
                    Physical::Unidentified(NativeCode::Unidentified)
                ),
                expected
            );
        }
    }

    #[test]
    fn media_keys_map_to_xf86_names() {
        let cases = [
            (keyboard::key::Named::AudioVolumeUp, "XF86AudioRaiseVolume"),
            (
                keyboard::key::Named::AudioVolumeDown,
                "XF86AudioLowerVolume",
            ),
            (keyboard::key::Named::AudioVolumeMute, "XF86AudioMute"),
            (keyboard::key::Named::BrightnessUp, "XF86MonBrightnessUp"),
            (
                keyboard::key::Named::BrightnessDown,
                "XF86MonBrightnessDown",
            ),
        ];
        for (named, expected) in cases {
            assert_eq!(
                hyprland_key_name(
                    &Key::Named(named),
                    Physical::Unidentified(NativeCode::Unidentified)
                ),
                expected
            );
        }
    }

    // -- Key mapping: fallback --

    #[test]
    fn unmapped_named_key_falls_back_to_physical_code() {
        assert_eq!(
            hyprland_key_name(
                &Key::Named(keyboard::key::Named::Fn),
                Physical::Unidentified(NativeCode::Xkb(191))
            ),
            "code:191"
        );
    }

    #[test]
    fn unidentified_key_falls_back_to_physical_code() {
        assert_eq!(
            hyprland_key_name(
                &Key::Unidentified,
                Physical::Unidentified(NativeCode::Xkb(42))
            ),
            "code:42"
        );
    }

    #[test]
    fn identified_physical_code_with_no_logical_mapping_uses_placeholder() {
        // See `physical_fallback`'s doc: a known limitation, asserted so a
        // future change to this behavior is a deliberate one.
        assert_eq!(
            hyprland_key_name(
                &Key::Named(keyboard::key::Named::Fn),
                Physical::Code(Code::Fn)
            ),
            "code:0"
        );
    }

    // -- Modifier side spelling --

    #[test]
    fn modifier_side_name_left_and_right() {
        assert_eq!(
            modifier_side_name(ModifierKey::Super, Location::Left),
            "SUPER_L"
        );
        assert_eq!(
            modifier_side_name(ModifierKey::Super, Location::Right),
            "SUPER_R"
        );
        assert_eq!(
            modifier_side_name(ModifierKey::Ctrl, Location::Right),
            "CTRL_R"
        );
    }

    #[test]
    fn modifier_side_name_defaults_to_left_for_standard_location() {
        assert_eq!(
            modifier_side_name(ModifierKey::Shift, Location::Standard),
            "SHIFT_L"
        );
    }

    // -- Capture builders --

    #[test]
    fn build_capture_orders_modifiers_canonically() {
        let shortcut = build_capture(
            IcedModifiers::SHIFT | IcedModifiers::LOGO,
            &character("t"),
            Physical::Code(Code::KeyT),
        );
        assert_eq!(shortcut.to_hyprland(), "SUPER + SHIFT + T");
    }

    #[test]
    fn build_capture_no_modifiers() {
        let shortcut = build_capture(
            IcedModifiers::empty(),
            &Key::Named(keyboard::key::Named::F5),
            Physical::Unidentified(NativeCode::Unidentified),
        );
        assert_eq!(shortcut.to_hyprland(), "F5");
    }

    #[test]
    fn build_modifier_tap_spells_super_l() {
        let shortcut = build_modifier_tap(ModifierKey::Super, Location::Left);
        assert_eq!(shortcut.to_hyprland(), "SUPER + SUPER_L");
        assert!(shortcut.is_modifier_tap());
    }

    // -- Capture state machine (`modifier_key_of` / `single_modifier_flags`) --

    #[test]
    fn modifier_key_of_recognizes_the_four_bind_modifiers() {
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::Super)),
            Some(ModifierKey::Super)
        );
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::Meta)),
            Some(ModifierKey::Super)
        );
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::Control)),
            Some(ModifierKey::Ctrl)
        );
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::Alt)),
            Some(ModifierKey::Alt)
        );
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::Shift)),
            Some(ModifierKey::Shift)
        );
    }

    #[test]
    fn modifier_key_of_is_none_for_a_non_modifier_key() {
        assert_eq!(modifier_key_of(&character("t")), None);
        assert_eq!(
            modifier_key_of(&Key::Named(keyboard::key::Named::AltGraph)),
            None
        );
    }

    #[test]
    fn single_modifier_flags_matches_iced_modifiers_bits() {
        assert_eq!(
            single_modifier_flags(ModifierKey::Super),
            IcedModifiers::LOGO
        );
        assert_eq!(
            single_modifier_flags(ModifierKey::Ctrl),
            IcedModifiers::CTRL
        );
        assert_eq!(single_modifier_flags(ModifierKey::Alt), IcedModifiers::ALT);
        assert_eq!(
            single_modifier_flags(ModifierKey::Shift),
            IcedModifiers::SHIFT
        );
    }

    /// Reproduces the `pending_tap` arm/disarm rule `ShortcutFieldWidget::
    /// update` implements (the widget's own state needs a live `Tree` to
    /// exercise end to end — this tests the same boolean logic in
    /// isolation, the same "pure step, unit-tested on its own" split
    /// `subsurface::registry::restack_pairs` already documents for its own
    /// widget-adjacent logic).
    #[test]
    fn pending_tap_arms_only_when_no_other_modifier_is_already_held() {
        let armed = (true && IcedModifiers::LOGO == single_modifier_flags(ModifierKey::Super))
            .then_some((ModifierKey::Super, Location::Left));
        assert_eq!(armed, Some((ModifierKey::Super, Location::Left)));

        // A second modifier already held alongside this one: `modifiers`
        // carries both bits, so it no longer equals the single-modifier
        // mask and the tap never arms.
        let not_armed = (true
            && (IcedModifiers::LOGO | IcedModifiers::SHIFT)
                == single_modifier_flags(ModifierKey::Super))
        .then_some((ModifierKey::Super, Location::Left));
        assert_eq!(not_armed, None);
    }
}
