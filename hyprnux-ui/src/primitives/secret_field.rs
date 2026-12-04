//! A field for a secret (a keyring's password, a secret's value) whose
//! content never goes through a `String` of ours: what is typed lands in a
//! [`SecretInput`], a byte buffer allocated once at its capacity, never
//! grown, zeroed on clear and on drop.
//!
//! ```ignore
//! // state: password: SecretInput::new(256)
//! primitives::secret_field(&state.password, SecretFieldOptions::default(), Message::Edited, Some(Message::Submit), &theme)
//! // submit: state.password.expose(|bytes| keyring.unlock(bytes)); state.password.clear();
//! ```
//!
//! What it guarantees, and what it cannot:
//!
//! - Typing appends the key's text to the buffer. That text first exists
//!   in iced's own keyboard event (a `SmolStr`), a copy outside our reach
//!   that is not zeroed.
//! - Masked, the field draws `len()` dots: nothing drawn depends on the
//!   content. Revealed (an explicit gesture), the text goes through iced's
//!   text layout buffers, which are not zeroed: a weaker guarantee.
//! - Editing happens at the end only: append, Backspace by grapheme (the
//!   removed bytes zeroed), Ctrl+A then Backspace, Delete or typing to
//!   empty it. There is no caret in the middle, so no bytes are ever moved.
//! - No input method is ever requested (no preedit), nothing is copied out
//!   (Ctrl+C and Ctrl+X do nothing, even revealed), and middle click and
//!   drops paste nothing.
//! - Paste follows [`PastePolicy`]: `Deny` (the default) refuses Ctrl+V and
//!   Shift+Insert. `Allow` copies the clipboard's text into the buffer and
//!   zeroes our copy at once; the clipboard and its own buffers keep theirs,
//!   which are not zeroed.
//! - A keystroke past the capacity is refused, the buffer left as it was;
//!   `on_full` lets the app say why.
//! - The buffer is wiped by [`SecretInput::clear`], on drop, when the
//!   window loses focus (`clear_on_window_blur`, the default) and when it
//!   is asked to close or closes. Under a layer-shell surface those window
//!   events may never come: there the app clears the input itself on
//!   submit, cancel and exit, and the widget's own wipe is only a second
//!   line of defence.

use std::cell::{Cell, RefCell};

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Paragraph as _, Renderer as _};
use iced::advanced::widget::operation::Focusable as FocusOperation;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{clipboard, mouse, renderer, Clipboard, Renderer as _, Shell};
use iced::keyboard::{self, key};
use iced::widget::text_input;
use iced::{alignment, window, Element, Event, Length, Pixels, Point, Rectangle, Size};
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroize;

use super::input::{eye_toggle_inset, eye_toggle_layer};
use crate::theme::HyprnuxTheme;

/// A secret being typed: a byte buffer of a fixed capacity, holding UTF-8.
/// The app owns it and hands `&SecretInput` to [`secret_field`]; every
/// method takes `&self`, so the field can write through that reference.
/// Not `Clone`, `Display`, `PartialEq` nor `Serialize`; its `Debug` shows
/// only its length.
///
/// ```compile_fail
/// let input = hyprnux_ui::primitives::SecretInput::new(8);
/// let _copy = input.clone();
/// ```
///
/// ```compile_fail
/// let input = hyprnux_ui::primitives::SecretInput::new(8);
/// let _ = input == hyprnux_ui::primitives::SecretInput::new(8);
/// ```
///
/// ```compile_fail
/// let input = hyprnux_ui::primitives::SecretInput::new(8);
/// let _text = format!("{input}");
/// ```
pub struct SecretInput {
    bytes: RefCell<Box<[u8]>>,
    /// How many bytes of `bytes` are the secret.
    len: Cell<usize>,
}

impl SecretInput {
    /// An empty input holding at most `max_bytes` bytes of UTF-8 (a
    /// character takes one to four).
    pub fn new(max_bytes: usize) -> Self {
        Self {
            bytes: RefCell::new(vec![0; max_bytes].into_boxed_slice()),
            len: Cell::new(0),
        }
    }

    /// The most bytes it holds.
    pub fn capacity(&self) -> usize {
        self.bytes.borrow().len()
    }

    /// How many characters it shows (grapheme clusters).
    pub fn len(&self) -> usize {
        self.with_str(|s| s.graphemes(true).count())
    }

    pub fn is_empty(&self) -> bool {
        self.len.get() == 0
    }

    /// Zeroes the secret in place.
    pub fn clear(&self) {
        let len = self.len.get();
        self.bytes.borrow_mut()[..len].zeroize();
        self.len.set(0);
    }

    /// Replaces the secret with `bytes` (UTF-8), to edit one the app
    /// already holds; leaves the input empty and returns `false` when they
    /// are not UTF-8 or would not fit.
    pub fn set(&self, bytes: &[u8]) -> bool {
        self.clear();
        match std::str::from_utf8(bytes) {
            Ok(text) => self.push(text),
            Err(_) => false,
        }
    }

    /// Hands the secret's bytes to `f`, for no longer than the call: copy
    /// them where they go (the keyring's own buffer), then [`Self::clear`].
    /// `f` must not call this input's methods: the buffer is borrowed for
    /// the call, and a `clear` inside would panic.
    pub fn expose<R>(&self, f: impl FnOnce(&[u8]) -> R) -> R {
        let bytes = self.bytes.borrow();
        f(&bytes[..self.len.get()])
    }

    /// Whether both hold the same secret, in a time that depends on their
    /// capacities only, never on where they differ: for "new" against
    /// "confirm".
    pub fn matches(&self, other: &SecretInput) -> bool {
        let (a, b) = (self.bytes.borrow(), other.bytes.borrow());
        let (a_len, b_len) = (self.len.get(), other.len.get());
        let mut diff = (a_len ^ b_len) as u64;
        for i in 0..a.len().max(b.len()) {
            let x = if i < a_len { a[i] } else { 0 };
            let y = if i < b_len { b[i] } else { 0 };
            diff |= u64::from(x ^ y);
        }
        diff == 0
    }

    /// Appends `text`, or leaves the input as it was and returns `false`
    /// when it would not fit.
    fn push(&self, text: &str) -> bool {
        let len = self.len.get();
        let mut bytes = self.bytes.borrow_mut();
        let Some(end) = len
            .checked_add(text.len())
            .filter(|&end| end <= bytes.len())
        else {
            return false;
        };
        bytes[len..end].copy_from_slice(text.as_bytes());
        self.len.set(end);
        true
    }

    /// Removes the last grapheme cluster, zeroing its bytes.
    fn pop(&self) {
        let len = self.len.get();
        let start = self.with_str(|s| {
            s.grapheme_indices(true)
                .next_back()
                .map_or(0, |(start, _)| start)
        });
        self.bytes.borrow_mut()[start..len].zeroize();
        self.len.set(start);
    }

    fn with_str<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        let bytes = self.bytes.borrow();
        // Only whole `&str`s are ever appended and only whole grapheme
        // clusters removed, so the bytes are always UTF-8.
        let text = std::str::from_utf8(&bytes[..self.len.get()]).unwrap_or_default();
        f(text)
    }

    #[cfg(test)]
    fn buffer_address(&self) -> *const u8 {
        self.bytes.borrow().as_ptr()
    }
}

impl std::fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecretInput(<redacted, {}>)", self.len())
    }
}

impl SecretInput {
    /// Zeroes the whole buffer, capacity included: what `Drop` runs.
    fn wipe_all(&mut self) {
        self.bytes.get_mut().zeroize();
        self.len.set(0);
    }
}

impl Drop for SecretInput {
    fn drop(&mut self) {
        self.wipe_all();
    }
}

impl zeroize::ZeroizeOnDrop for SecretInput {}

/// Whether a [`secret_field`] takes pasted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PastePolicy {
    /// Ctrl+V and Shift+Insert do nothing.
    #[default]
    Deny,
    /// The clipboard's text is appended (see the module doc for what that
    /// leaves behind). Only for a value where pasting a token is the point.
    Allow,
}

/// A [`secret_field`]'s eye: shown only when given.
#[derive(Debug, Clone)]
pub struct Reveal<Message> {
    pub revealed: bool,
    /// What the eye says it does (read by screen readers and its tooltip).
    pub label: String,
    pub on_toggle: Message,
}

/// How a [`secret_field`] behaves, built with `..Default::default()`.
#[derive(Debug, Clone)]
pub struct SecretFieldOptions<'a, Message> {
    pub placeholder: &'a str,
    pub invalid: bool,
    pub disabled: bool,
    /// `None`: no eye at all, the content is never shown.
    pub reveal: Option<Reveal<Message>>,
    pub paste: PastePolicy,
    /// Sent when a keystroke is refused because the input is full.
    pub on_full: Option<Message>,
    /// Wipe the input when the window loses focus.
    pub clear_on_window_blur: bool,
    pub id: Option<iced::widget::Id>,
    /// Focused when it first appears.
    pub autofocus: bool,
}

impl<Message> Default for SecretFieldOptions<'_, Message> {
    fn default() -> Self {
        Self {
            placeholder: "",
            invalid: false,
            disabled: false,
            reveal: None,
            paste: PastePolicy::Deny,
            on_full: None,
            clear_on_window_blur: true,
            id: None,
            autofocus: false,
        }
    }
}

/// A single-line field for `input`, in a text field's frame. `on_edit` is
/// sent after every change of the input (it carries nothing: read
/// `input.len()`), `on_submit` on Enter.
pub fn secret_field<'a, Message: Clone + 'a>(
    input: &'a SecretInput,
    options: SecretFieldOptions<'a, Message>,
    on_edit: Message,
    on_submit: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let xs = theme.spacing().xs;
    let right = if options.reveal.is_some() {
        eye_toggle_inset(theme)
    } else {
        xs
    };
    let field = Element::new(SecretField {
        input,
        placeholder: options.placeholder.to_string(),
        disabled: options.disabled,
        revealed: options
            .reveal
            .as_ref()
            .is_some_and(|reveal| reveal.revealed),
        paste: options.paste,
        on_full: options.on_full,
        clear_on_window_blur: options.clear_on_window_blur,
        id: options.id,
        autofocus: options.autofocus,
        on_edit,
        on_submit,
        style: Box::new(theme.input_style(options.invalid)),
        font: theme.fonts().text,
        size: theme.typography().body,
        padding: (xs, right),
        height: theme.sizing().input_height,
    });
    match options.reveal {
        Some(reveal) if !options.disabled => iced::widget::stack![
            field,
            eye_toggle_layer(reveal.revealed, reveal.label, reveal.on_toggle, theme)
        ]
        .width(Length::Fill)
        .into(),
        _ => field,
    }
}

type InputStyle = Box<dyn Fn(&iced::Theme, text_input::Status) -> text_input::Style>;

struct SecretField<'a, Message> {
    input: &'a SecretInput,
    placeholder: String,
    disabled: bool,
    revealed: bool,
    paste: PastePolicy,
    on_full: Option<Message>,
    clear_on_window_blur: bool,
    id: Option<iced::widget::Id>,
    autofocus: bool,
    on_edit: Message,
    on_submit: Option<Message>,
    style: InputStyle,
    font: iced::Font,
    size: f32,
    /// Left and right padding (the right one leaves room for the eye).
    padding: (f32, f32),
    height: f32,
}

/// The field's own state: focused, and everything selected (Ctrl+A).
#[derive(Default)]
struct State {
    focused: bool,
    select_all: bool,
    hovered: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretFieldState")
            .field("focused", &self.focused)
            .field("select_all", &self.select_all)
            .finish()
    }
}

impl FocusOperation for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
        self.select_all = false;
    }
}

/// What a key does to the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyAction {
    Submit,
    Erase,
    SelectAll,
    Paste,
    /// Copy, cut and anything else the field swallows.
    Swallow,
    Insert,
    /// Not the field's (Tab, Escape, arrows): left to others.
    Ignore,
}

fn key_action(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    text: Option<&str>,
) -> KeyAction {
    match key.as_ref() {
        key::Key::Named(key::Named::Enter) => KeyAction::Submit,
        key::Key::Named(key::Named::Backspace | key::Named::Delete) => KeyAction::Erase,
        key::Key::Named(key::Named::Insert) if modifiers.shift() => KeyAction::Paste,
        key::Key::Character(c) if modifiers.command() => match c {
            "a" | "A" => KeyAction::SelectAll,
            "v" | "V" => KeyAction::Paste,
            _ => KeyAction::Swallow,
        },
        _ if modifiers.alt() || modifiers.logo() => KeyAction::Ignore,
        _ => match text {
            Some(text) if !text.is_empty() && !text.chars().any(char::is_control) => {
                KeyAction::Insert
            }
            _ => KeyAction::Ignore,
        },
    }
}

impl<'a, Message: Clone> SecretField<'a, Message> {
    /// Appends `text` (after an empty-first on select-all), or reports a
    /// refusal; `true` when the input changed.
    fn insert(&self, state: &mut State, text: &str, shell: &mut Shell<'_, Message>) -> bool {
        let mut changed = false;
        if state.select_all {
            self.input.clear();
            state.select_all = false;
            changed = true;
        }
        if self.input.push(text) {
            changed = true;
        } else if let Some(on_full) = &self.on_full {
            shell.publish(on_full.clone());
        }
        changed
    }
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for SecretField<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            focused: self.autofocus && !self.disabled,
            ..State::default()
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(self.height), Size::ZERO))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if !self.disabled {
            // Tells an operation only that this is a text field (a modal
            // focuses its first one): `TextEntry` is an empty marker, and
            // nothing of the input goes with it.
            operation.custom(
                self.id.as_ref(),
                layout.bounds(),
                &mut crate::components::focus::TextEntry,
            );
            let state = tree.state.downcast_mut::<State>();
            operation.focusable(self.id.as_ref(), layout.bounds(), state);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let hovered = cursor.is_over(bounds);
        if hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        // The window's events wipe the input whatever the field's state.
        match event {
            Event::Window(window::Event::Unfocused) if self.clear_on_window_blur => {
                self.wipe(state, shell);
                return;
            }
            Event::Window(window::Event::CloseRequested | window::Event::Closed) => {
                self.wipe(state, shell);
                return;
            }
            _ => {}
        }
        if self.disabled {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let focused = hovered;
                if focused != state.focused {
                    state.focused = focused;
                    state.select_all = false;
                    shell.request_redraw();
                }
                if focused {
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) if state.focused => {
                let changed = match key_action(key, *modifiers, text.as_deref()) {
                    KeyAction::Ignore => return,
                    KeyAction::Submit => {
                        if let Some(on_submit) = &self.on_submit {
                            shell.publish(on_submit.clone());
                        }
                        false
                    }
                    KeyAction::Erase => {
                        if state.select_all {
                            self.input.clear();
                            state.select_all = false;
                        } else {
                            self.input.pop();
                        }
                        true
                    }
                    KeyAction::SelectAll => {
                        state.select_all = !self.input.is_empty();
                        shell.request_redraw();
                        false
                    }
                    KeyAction::Paste => match self.paste {
                        PastePolicy::Deny => false,
                        PastePolicy::Allow => match clipboard.read(clipboard::Kind::Standard) {
                            Some(mut pasted) => {
                                let pasted_line: &str = pasted.lines().next().unwrap_or_default();
                                let changed = self.insert(state, pasted_line, shell);
                                pasted.zeroize();
                                changed
                            }
                            None => false,
                        },
                    },
                    KeyAction::Swallow => false,
                    KeyAction::Insert => match text {
                        Some(text) => self.insert(state, text, shell),
                        None => false,
                    },
                };
                if changed {
                    shell.publish(self.on_edit.clone());
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let status = if self.disabled {
            text_input::Status::Disabled
        } else if state.focused {
            text_input::Status::Focused {
                is_hovered: state.hovered,
            }
        } else if state.hovered {
            text_input::Status::Hovered
        } else {
            text_input::Status::Active
        };
        let style = (self.style)(theme, status);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: style.border,
                ..renderer::Quad::default()
            },
            style.background,
        );

        let (left, right) = self.padding;
        let area = Rectangle {
            x: bounds.x + left,
            y: bounds.y,
            width: (bounds.width - left - right).max(0.0),
            height: bounds.height,
        };
        let empty = self.input.is_empty();
        let paragraph = if empty {
            <iced::Renderer as text::Renderer>::Paragraph::with_text(
                self.line(&self.placeholder, area.height),
            )
        } else if self.revealed {
            self.input.with_str(|secret| {
                <iced::Renderer as text::Renderer>::Paragraph::with_text(
                    self.line(secret, area.height),
                )
            })
        } else {
            let dots = "\u{2022}".repeat(self.input.len());
            <iced::Renderer as text::Renderer>::Paragraph::with_text(self.line(&dots, area.height))
        };
        let width = if empty { 0.0 } else { paragraph.min_width() };
        let clip = area.intersection(viewport).unwrap_or(area);

        if state.select_all && !empty {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: area.x,
                        y: area.center_y() - self.size * 0.7,
                        width: width.min(area.width),
                        height: self.size * 1.4,
                    },
                    ..renderer::Quad::default()
                },
                style.selection,
            );
        }
        let color = if empty {
            style.placeholder
        } else {
            style.value
        };
        renderer.fill_paragraph(&paragraph, Point::new(area.x, area.center_y()), color, clip);

        if state.focused && !self.disabled && !state.select_all {
            let x = (area.x + width + 1.0).min(area.x + area.width);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x,
                        y: area.center_y() - self.size * 0.6,
                        width: 1.0,
                        height: self.size * 1.2,
                    },
                    ..renderer::Quad::default()
                },
                style.value,
            );
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !self.disabled && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<Message: Clone> SecretField<'_, Message> {
    /// `content` in the field's font and size, one line, centered on a box
    /// `height` tall.
    fn line<'t>(&self, content: &'t str, height: f32) -> text::Text<&'t str> {
        text::Text {
            content,
            bounds: Size::new(f32::INFINITY, height),
            size: Pixels(self.size),
            line_height: text::LineHeight::default(),
            font: self.font,
            align_x: text::Alignment::Left,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        }
    }

    /// Zeroes the input after a window event, and says so when it held
    /// something.
    fn wipe(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        state.select_all = false;
        if !self.input.is_empty() {
            self.input.clear();
            shell.publish(self.on_edit.clone());
            shell.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(input: &SecretInput) -> Vec<u8> {
        input.bytes.borrow().to_vec()
    }

    /// Typing appends in place; Backspace removes a whole grapheme and
    /// zeroes its bytes in the live buffer; clear zeroes everything.
    #[test]
    fn edits_happen_in_the_live_buffer_and_leave_zeros() {
        let input = SecretInput::new(16);
        assert!(input.push("ab"));
        assert!(input.push("e\u{301}")); // é as e + combining accent
        assert_eq!(input.len(), 3);
        input.pop();
        assert_eq!(input.len(), 2);
        assert_eq!(&bytes(&input)[..5], b"ab\0\0\0");
        input.clear();
        assert!(input.is_empty());
        assert!(bytes(&input).iter().all(|&b| b == 0));
    }

    /// The buffer is allocated once: thousands of edits never move it, and
    /// a keystroke past the capacity is refused with the buffer intact.
    #[test]
    fn the_buffer_never_moves_and_refuses_past_its_capacity() {
        let input = SecretInput::new(8);
        let address = input.buffer_address();
        for _ in 0..5000 {
            input.push("x");
            input.pop();
        }
        assert_eq!(input.buffer_address(), address);
        assert!(input.push("1234567"));
        assert!(!input.push("89"), "9 bytes do not fit in 8");
        assert_eq!(input.expose(|b| b.to_vec()), b"1234567");
        assert_eq!(input.buffer_address(), address);
        assert_eq!(input.capacity(), 8);
    }

    /// `set` replaces the secret; bytes that are not UTF-8 or too long
    /// leave it empty.
    #[test]
    fn set_replaces_or_leaves_it_empty() {
        let input = SecretInput::new(8);
        assert!(input.set(b"hunter2"));
        assert_eq!(input.expose(<[u8]>::to_vec), b"hunter2");
        assert!(!input.set(b"far too long"));
        assert!(input.is_empty());
        assert!(!input.set(&[0xff, 0xfe]));
        assert!(input.is_empty() && bytes(&input).iter().all(|&b| b == 0));
    }

    /// `matches` compares contents and lengths, not capacities.
    #[test]
    fn matches_compares_the_secrets_only() {
        let (a, b, c) = (
            SecretInput::new(8),
            SecretInput::new(32),
            SecretInput::new(8),
        );
        a.push("hunter2");
        b.push("hunter2");
        c.push("hunter3");
        assert!(a.matches(&b) && b.matches(&a));
        assert!(!a.matches(&c));
        let d = SecretInput::new(8);
        d.push("hunter");
        assert!(!a.matches(&d), "a prefix is not a match");
    }

    /// Debug shows the length, never the content; Deny is the default.
    #[test]
    fn debug_is_redacted_and_paste_is_denied_by_default() {
        let input = SecretInput::new(8);
        input.push("secret");
        let shown = format!("{input:?}");
        assert_eq!(shown, "SecretInput(<redacted, 6>)");
        assert_eq!(PastePolicy::default(), PastePolicy::Deny);
        let options: SecretFieldOptions<'_, ()> = SecretFieldOptions::default();
        assert_eq!(options.paste, PastePolicy::Deny);
        assert!(options.reveal.is_none() && options.clear_on_window_blur);
    }

    /// The keys: Enter submits, Backspace and Delete erase, Ctrl+A selects
    /// all, Ctrl+V and Shift+Insert paste, Ctrl+C and Ctrl+X do nothing,
    /// Tab and control characters are left to others.
    #[test]
    fn keys_map_to_their_actions() {
        use keyboard::Modifiers as M;
        let ch = |c: &str| keyboard::Key::Character(c.into());
        let named = keyboard::Key::Named;
        assert_eq!(
            key_action(&named(key::Named::Enter), M::empty(), None),
            KeyAction::Submit
        );
        assert_eq!(
            key_action(&named(key::Named::Backspace), M::empty(), None),
            KeyAction::Erase
        );
        assert_eq!(
            key_action(&named(key::Named::Delete), M::empty(), None),
            KeyAction::Erase
        );
        assert_eq!(
            key_action(&ch("a"), M::CTRL, Some("a")),
            KeyAction::SelectAll
        );
        assert_eq!(key_action(&ch("v"), M::CTRL, Some("v")), KeyAction::Paste);
        assert_eq!(
            key_action(&named(key::Named::Insert), M::SHIFT, None),
            KeyAction::Paste
        );
        assert_eq!(key_action(&ch("c"), M::CTRL, Some("c")), KeyAction::Swallow);
        assert_eq!(key_action(&ch("x"), M::CTRL, Some("x")), KeyAction::Swallow);
        assert_eq!(
            key_action(&ch("k"), M::empty(), Some("k")),
            KeyAction::Insert
        );
        assert_eq!(key_action(&ch("K"), M::SHIFT, Some("K")), KeyAction::Insert);
        assert_eq!(
            key_action(&named(key::Named::Tab), M::empty(), Some("\t")),
            KeyAction::Ignore
        );
        assert_eq!(
            key_action(&named(key::Named::Escape), M::empty(), None),
            KeyAction::Ignore
        );
    }

    /// What `Drop` runs zeroes the whole buffer, past the secret's end
    /// too.
    #[test]
    fn what_drop_runs_zeroes_the_whole_buffer() {
        let mut input = SecretInput::new(8);
        input.push("secret");
        input.wipe_all();
        assert!(bytes(&input).iter().all(|&b| b == 0));
        assert_eq!(input.len.get(), 0);
    }

    mod widget {
        use super::*;
        use crate::internal::test_support::Harness;

        #[derive(Debug, Clone, PartialEq)]
        enum Msg {
            Edit,
            Full,
            Submit,
        }

        /// A clipboard holding "token".
        struct Holding;

        impl Clipboard for Holding {
            fn read(&self, _kind: clipboard::Kind) -> Option<String> {
                Some("token".to_string())
            }

            fn write(&mut self, _kind: clipboard::Kind, _contents: String) {}
        }

        fn field(
            capacity: usize,
            options: SecretFieldOptions<'static, Msg>,
        ) -> (&'static SecretInput, Harness<Msg>) {
            let input: &'static SecretInput = Box::leak(Box::new(SecretInput::new(capacity)));
            let theme = HyprnuxTheme::new(true);
            let element = secret_field(input, options, Msg::Edit, Some(Msg::Submit), &theme);
            (input, Harness::new(element))
        }

        fn focused() -> SecretFieldOptions<'static, Msg> {
            SecretFieldOptions {
                autofocus: true,
                on_full: Some(Msg::Full),
                ..SecretFieldOptions::default()
            }
        }

        fn key(text: &str, modifiers: keyboard::Modifiers) -> Event {
            let key = keyboard::Key::Character(text.into());
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers,
                text: Some(text.into()),
                repeat: false,
            })
        }

        fn named(named: key::Named) -> Event {
            let key = keyboard::Key::Named(named);
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            })
        }

        fn typed(input: &SecretInput) -> Vec<u8> {
            input.expose(<[u8]>::to_vec)
        }

        /// Focused, typing appends and says so; Backspace removes; Enter
        /// submits. Not focused, keys pass by.
        #[test]
        fn typing_edits_only_while_focused() {
            let (input, mut harness) = field(16, focused());
            let none = keyboard::Modifiers::empty();
            assert_eq!(
                harness.send(key("a", none), &mut clipboard::Null),
                vec![Msg::Edit]
            );
            harness.send(key("b", none), &mut clipboard::Null);
            assert_eq!(typed(input), b"ab");
            harness.send(named(key::Named::Backspace), &mut clipboard::Null);
            assert_eq!(typed(input), b"a");
            assert_eq!(
                harness.send(named(key::Named::Enter), &mut clipboard::Null),
                vec![Msg::Submit]
            );

            let (input, mut harness) = field(16, SecretFieldOptions::default());
            assert!(harness
                .send(key("a", none), &mut clipboard::Null)
                .is_empty());
            assert!(input.is_empty());
        }

        /// Deny pastes nothing, even with text on the clipboard; Allow
        /// appends it. Copy and cut never write.
        #[test]
        fn paste_follows_the_policy() {
            let (input, mut harness) = field(16, focused());
            harness.send(key("v", keyboard::Modifiers::CTRL), &mut Holding);
            assert!(input.is_empty());
            let (input, mut harness) = field(
                16,
                SecretFieldOptions {
                    paste: PastePolicy::Allow,
                    ..focused()
                },
            );
            assert_eq!(
                harness.send(key("v", keyboard::Modifiers::CTRL), &mut Holding),
                vec![Msg::Edit]
            );
            assert_eq!(typed(input), b"token");
        }

        /// A keystroke past the capacity is refused, the input intact, and
        /// `on_full` sent.
        #[test]
        fn a_full_input_refuses_and_says_so() {
            let (input, mut harness) = field(2, focused());
            let none = keyboard::Modifiers::empty();
            harness.send(key("a", none), &mut clipboard::Null);
            harness.send(key("b", none), &mut clipboard::Null);
            assert_eq!(
                harness.send(key("c", none), &mut clipboard::Null),
                vec![Msg::Full]
            );
            assert_eq!(typed(input), b"ab");
        }

        /// Ctrl+A then Backspace empties it.
        #[test]
        fn select_all_then_erase_empties() {
            let (input, mut harness) = field(16, focused());
            let none = keyboard::Modifiers::empty();
            harness.send(key("a", none), &mut clipboard::Null);
            harness.send(key("b", none), &mut clipboard::Null);
            harness.send(key("a", keyboard::Modifiers::CTRL), &mut clipboard::Null);
            harness.send(named(key::Named::Backspace), &mut clipboard::Null);
            assert!(input.is_empty());
        }

        /// The window losing focus wipes it (unless told not to); the window
        /// closing always does.
        #[test]
        fn the_window_wipes_it() {
            let (input, mut harness) = field(16, focused());
            harness.send(key("a", keyboard::Modifiers::empty()), &mut clipboard::Null);
            let blur = Event::Window(window::Event::Unfocused);
            assert_eq!(
                harness.send(blur.clone(), &mut clipboard::Null),
                vec![Msg::Edit]
            );
            assert!(input.is_empty());

            let (input, mut harness) = field(
                16,
                SecretFieldOptions {
                    clear_on_window_blur: false,
                    ..focused()
                },
            );
            harness.send(key("a", keyboard::Modifiers::empty()), &mut clipboard::Null);
            harness.send(blur, &mut clipboard::Null);
            assert_eq!(typed(input), b"a");
            harness.send(
                Event::Window(window::Event::CloseRequested),
                &mut clipboard::Null,
            );
            assert!(input.is_empty());
        }

        /// A field is one Tab stop; a disabled one is none.
        #[test]
        fn a_disabled_field_is_no_tab_stop() {
            let (_, mut harness) = field(16, SecretFieldOptions::default());
            assert_eq!(harness.stops(), 1);
            let (_, mut harness) = field(
                16,
                SecretFieldOptions {
                    disabled: true,
                    ..SecretFieldOptions::default()
                },
            );
            assert_eq!(harness.stops(), 0);
        }
    }

    /// What an operation learns of a secret field, masked or revealed: that
    /// it is a text field (the empty `TextEntry` marker) and a focusable,
    /// never its content.
    #[test]
    fn operations_learn_that_it_is_a_text_field_and_nothing_of_its_content() {
        use crate::components::focus::TextEntry;
        use iced::advanced::widget::operation::{Focusable, TextInput};

        #[derive(Default)]
        struct Spy {
            texts: Vec<String>,
            text_inputs: usize,
            markers: usize,
            others: usize,
            focusables: usize,
        }

        impl Operation for Spy {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            // font-scan-allow: `Operation::text`, recorded, not a text widget.
            fn text(&mut self, _id: Option<&iced::widget::Id>, _bounds: Rectangle, text: &str) {
                self.texts.push(text.to_owned());
            }

            fn text_input(
                &mut self,
                _id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                _state: &mut dyn TextInput,
            ) {
                self.text_inputs += 1;
            }

            fn custom(
                &mut self,
                _id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                state: &mut dyn std::any::Any,
            ) {
                if state.is::<TextEntry>() {
                    self.markers += 1;
                } else {
                    self.others += 1;
                }
            }

            fn focusable(
                &mut self,
                _id: Option<&iced::widget::Id>,
                _bounds: Rectangle,
                _state: &mut dyn Focusable,
            ) {
                self.focusables += 1;
            }
        }

        assert_eq!(std::mem::size_of::<TextEntry>(), 0);
        let theme = crate::theme::HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let input = SecretInput::new(16);
        assert!(input.set(b"hunter2"));
        for revealed in [false, true] {
            let options = SecretFieldOptions {
                reveal: Some(Reveal {
                    revealed,
                    label: "Show".to_owned(),
                    on_toggle: (),
                }),
                ..Default::default()
            };
            let mut field: Element<'_, ()> = secret_field(&input, options, (), None, &theme);
            let mut tree = Tree::new(&field);
            let node = field.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(320.0, 60.0)),
            );
            let mut spy = Spy::default();
            field
                .as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &renderer, &mut spy);
            assert_eq!(spy.markers, 1, "revealed: {revealed}");
            assert_eq!(spy.others, 0);
            assert_eq!(spy.text_inputs, 0);
            assert!(spy.focusables >= 1);
            assert!(
                spy.texts.iter().all(|text| !text.contains("hunter")),
                "{:?}",
                spy.texts
            );
        }
    }
}
