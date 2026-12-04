use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Shell};
use iced::keyboard::{self, key};
use iced::widget::{button as iced_button, container, text_editor, text_input, Stack};
use iced::{Element, Event, Length, Rectangle, Size};

// A primitive reaching into `components` is not the norm (primitives are
// meant to be composed *into* components, not the reverse) — but
// `primitives::glass` already crosses this exact boundary for
// `components::glass_item`, and `components::tooltip` is the only way to
// surface `password_field`'s eye-toggle label at all in this iced version
// (see that function's doc comment).
use crate::components::focus::{focusable, FocusProbe};
use crate::components::tooltip::{tooltip, TooltipPosition};
use crate::icons::{icon_text, IconName};
use crate::primitives::button::button_ring_radius;
use crate::theme::{ButtonVariant, HyprnuxTheme};

/// The eye show/hide toggle layered over `password_field`/
/// `password_field_read_only`'s trailing edge — factored out since both
/// build it identically. A `Ghost` `iced_button` wrapped in
/// [`focusable`] (Tab/Shift+Tab traversal, a drawn `border_focus`
/// ring, `Enter`/`Space` activating `on_toggle`), then a hover [`tooltip`]
/// naming its current action.
pub(super) fn eye_toggle_layer<'a, Message: Clone + 'a>(
    revealed: bool,
    toggle_label: impl Into<String>,
    on_toggle: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let icon_small = theme.sizing().icon_small;
    let eye_icon = if revealed {
        IconName::EyeSlash
    } else {
        IconName::Eye
    };
    let activate = on_toggle.clone();
    let eye_button = iced_button(icon_text(eye_icon, icon_small))
        .padding(eye_button_padding(theme))
        .style(theme.button_style(ButtonVariant::Ghost))
        .on_press(on_toggle);
    let eye_button = focusable(eye_button, Some(activate), button_ring_radius(theme), theme);
    let eye_button = tooltip(eye_button, toggle_label, TooltipPosition::Top, theme);

    container(eye_button)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::Alignment::End)
        .align_y(iced::Alignment::Center)
        .padding([0.0, eye_edge_gap(theme)])
        .into()
}

/// The eye button's own padding, read by [`eye_toggle_layer`] and
/// [`eye_toggle_inset`] alike; [`eye_edge_gap`] is its gap from the edge.
fn eye_button_padding(theme: &HyprnuxTheme) -> f32 {
    theme.spacing().xxs
}

fn eye_edge_gap(theme: &HyprnuxTheme) -> f32 {
    theme.spacing().xs
}

/// The room a field keeps at its right edge for [`eye_toggle_layer`]: the
/// button (icon and padding), its edge gap, and a small space before it.
pub(super) fn eye_toggle_inset(theme: &HyprnuxTheme) -> f32 {
    let padding = eye_button_padding(theme);
    theme.sizing().icon_small + padding * 2.0 + eye_edge_gap(theme) + theme.spacing().xxs
}

/// Wraps a text input in a fixed-height, vertically-centered container so
/// the rendered height is exactly `sizing.input_height` — `TextInput` has
/// no `.height()` setter of its own in this iced version.
pub(super) fn fixed_height<'a, Message: 'a>(
    input: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(input)
        .width(Length::Fill)
        .center_y(Length::Fixed(theme.sizing().input_height))
        .into()
}

/// Single-line text input with glass-backed styling.
pub fn text_field<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.input_style(false);
    fixed_height(
        text_input(placeholder, value)
            .on_input(on_change)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .padding(theme.spacing().xs)
            .style(style),
        theme,
    )
}

/// A visually disabled text field (no `on_input`), for demoing/using the
/// `Status::Disabled` styling.
pub fn text_field_disabled<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.input_style(false);
    fixed_height(
        text_input(placeholder, value)
            .on_input_maybe(None::<fn(String) -> Message>)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .padding(theme.spacing().xs)
            .style(style),
        theme,
    )
}

/// `text_field` with Enter-to-submit and an error (`invalid`) state — kept
/// as a separate function rather than added to `text_field` itself, since
/// `text_field`'s existing signature/return type is depended on directly
/// (without a `.into()`) by `hyprnux-settings`'s `render_sub_control` match
/// arms; changing it there would be a breaking change to a consumer this
/// crate doesn't own. `on_submit` fires on Enter via `on_submit_maybe`,
/// same as a bare `text_input`. `invalid` applies `HyprnuxTheme::input_style`'s
/// shared error styling: `colors.danger` border at every non-disabled
/// status plus a faint danger tint mixed into the fill — never a layout
/// shift, since border widths match the non-error path exactly.
pub fn text_field_validated<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    on_submit: Option<Message>,
    invalid: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.input_style(invalid);
    fixed_height(
        text_input(placeholder, value)
            .on_input(on_change)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .padding(theme.spacing().xs)
            .on_submit_maybe(on_submit)
            .style(style),
        theme,
    )
}

/// Larger text input — a single-line `text_input` with increased padding.
/// Does NOT provide multi-line editing: use [`text_editor_field`] for that.
pub fn text_area<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.input_style(false);
    text_input(placeholder, value)
        .on_input(on_change)
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .padding(theme.spacing().sm)
        .style(style)
        .into()
}

/// Multi-line text input: iced's `text_editor` in
/// [`text_field`]'s style — the same fill, border, focus ring and hover
/// (`HyprnuxTheme::input_style`), the `danger` border while `invalid` —
/// `lines_visible` lines tall, scrolling inside past that. Words wrap and
/// line breaks are kept. The caller owns `content`
/// (`text_editor::Content::with_text(..)`) and applies each action
/// (`content.perform(action)`) in its update; a length limit or counter is
/// the caller's too. A real Tab stop: `text_editor` implements iced's
/// focus operation itself.
pub fn text_editor_field<'a, Message: Clone + 'a>(
    content: &'a text_editor::Content,
    placeholder: &'a str,
    lines_visible: u16,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
    invalid: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    editor_field(content, placeholder, lines_visible, invalid, false, theme)
        .on_action(on_action)
        .into()
}

/// A visually disabled [`text_editor_field`]: shows `content`, reacts to
/// nothing (`text_editor::Status::Disabled`).
pub fn text_editor_field_disabled<'a, Message: Clone + 'a>(
    content: &'a text_editor::Content,
    placeholder: &'a str,
    lines_visible: u16,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    editor_field(content, placeholder, lines_visible, false, true, theme).into()
}

/// The editor both [`text_editor_field`]s build, before `on_action`.
fn editor_field<'a, Message: Clone + 'a>(
    content: &'a text_editor::Content,
    placeholder: &'a str,
    lines_visible: u16,
    invalid: bool,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> iced::widget::TextEditor<'a, iced::advanced::text::highlighter::PlainText, Message> {
    let padding = theme.spacing().xs;
    let line_height = iced::widget::text::LineHeight::default();
    let size = theme.typography().body;
    // Rounded up, plus a pixel: at exactly `lines_visible` lines the text
    // layout drops the last one to float rounding.
    let lines = line_height.to_absolute(size.into()).0 * f32::from(lines_visible.max(1));
    let height = lines.ceil() + 1.0 + padding * 2.0;
    let input = theme.input_style(invalid);
    iced::widget::text_editor(content)
        .placeholder(placeholder)
        .font(theme.fonts().text)
        .size(size)
        .line_height(line_height)
        .padding(padding)
        .height(Length::Fixed(height))
        .wrapping(iced::widget::text::Wrapping::Word)
        .style(move |theme: &iced::Theme, status: text_editor::Status| {
            // Forced for the disabled field: iced draws with the status of
            // the last redraw and a freshly built editor starts `Active`,
            // so a disabled one would draw at full ink until then.
            let status = match status {
                _ if disabled => text_input::Status::Disabled,
                text_editor::Status::Active => text_input::Status::Active,
                text_editor::Status::Hovered => text_input::Status::Hovered,
                text_editor::Status::Focused { is_hovered } => {
                    text_input::Status::Focused { is_hovered }
                }
                text_editor::Status::Disabled => text_input::Status::Disabled,
            };
            let style = input(theme, status);
            text_editor::Style {
                background: style.background,
                border: style.border,
                placeholder: style.placeholder,
                value: style.value,
                selection: style.selection,
            }
        })
}

/// Search field with a leading MagnifyingGlass icon and a trailing X clear
/// button (shown only once `value` is non-empty).
///
/// **Single-frame construction:** the icon and the real `text_input` are
/// not placed side by side in a `row` inside a second, separately-bordered
/// `SurfaceLevel::Thick` container, because the `text_input`'s own reactive
/// (idle/hover/focus) border from `HyprnuxTheme::input_style` would nest
/// inside that outer static border — a visible box within a box. The field
/// follows the same construction `password_field` uses for its eye toggle
/// (see that function's doc): the `text_input` is stretched to `Length::Fill` so
/// its own layout box — and therefore its own reactive border — spans the
/// *whole* control, with left padding widened for the icon and right
/// padding widened for the clear button; both are layered on top via
/// `Stack` (`ButtonVariant::Ghost`-equivalent, no border of its own)
/// instead of sitting beside the input in a `row`. Exactly one visible
/// frame results, and it is the real `text_input::Status`-driven one.
pub fn search_field<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    on_clear: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    search_field_inner(placeholder, value, on_change, on_clear, None, None, theme)
}

/// [`search_field`] with a widget id, so the app can move focus to it with
/// [`focus_search_field`] (a `/` or Ctrl+K shortcut, focus given back after
/// a dialog). The field never takes focus by itself.
pub fn search_field_with_id<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    on_clear: Message,
    id: impl Into<widget::Id>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    search_field_inner(
        placeholder,
        value,
        on_change,
        on_clear,
        Some(id.into()),
        None,
        theme,
    )
}

/// [`search_field_with_id`] that also reports Up, Down, Escape and Enter while it
/// has focus, for a suggestion list under it. `on_key` returning `None`
/// leaves the key to the field: Escape then blurs it, as usual. A key the
/// caller takes is not seen by the field, so Escape closing the
/// suggestions keeps the focus in the field. With Ctrl, Alt or Super held
/// nothing is reported, so an app shortcut such as Alt+Up still works.
/// The field has no submit of its own: take Enter to run the search.
pub fn search_field_with_keys<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    on_clear: Message,
    id: impl Into<widget::Id>,
    on_key: impl Fn(SearchFieldKey) -> Option<Message> + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    search_field_inner(
        placeholder,
        value,
        on_change,
        on_clear,
        Some(id.into()),
        Some(Box::new(on_key)),
        theme,
    )
}

/// The task that moves keyboard focus to the [`search_field_with_id`]
/// whose id is `id`.
pub fn focus_search_field<Message>(id: impl Into<widget::Id>) -> iced::Task<Message> {
    iced::widget::operation::focus(id.into())
}

/// A key [`search_field_with_keys`] reports while it has focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFieldKey {
    Up,
    Down,
    Escape,
    /// Taken by the caller, Enter runs its search or picks the highlighted
    /// suggestion.
    Enter,
}

impl SearchFieldKey {
    fn from_key(key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Self> {
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return None;
        }
        match key {
            keyboard::Key::Named(key::Named::ArrowUp) => Some(Self::Up),
            keyboard::Key::Named(key::Named::ArrowDown) => Some(Self::Down),
            keyboard::Key::Named(key::Named::Escape) => Some(Self::Escape),
            keyboard::Key::Named(key::Named::Enter) => Some(Self::Enter),
            _ => None,
        }
    }
}

type OnSearchKey<'a, Message> = Box<dyn Fn(SearchFieldKey) -> Option<Message> + 'a>;

fn search_field_inner<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    on_clear: Message,
    id: Option<widget::Id>,
    on_key: Option<OnSearchKey<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let icon_small = theme.sizing().icon_small;
    let xxs = theme.spacing().xxs;
    let xs = theme.spacing().xs;
    // Room reserved on each edge the input's own padding leaves for the
    // icon/clear button layered on top of it — same `button_span`/
    // `right_inset` reasoning as `password_field`'s eye toggle.
    let icon_span = icon_small + xxs * 2.0;
    let left_inset = icon_span + xs;
    let clear_span = icon_small + xxs * 2.0;
    let right_inset = if value.is_empty() {
        xs
    } else {
        clear_span + xxs + xs
    };

    let style = theme.input_style(false);
    let input = text_input(placeholder, value)
        .on_input(on_change)
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .padding(iced::Padding {
            top: xs,
            right: right_inset,
            bottom: xs,
            left: left_inset,
        })
        .style(style)
        .width(Length::Fill);
    let input = match id {
        Some(id) => input.id(id),
        None => input,
    };
    let input: Element<'a, Message> = match on_key {
        Some(on_key) => Element::new(SearchKeys {
            content: input.into(),
            on_key,
        }),
        None => input.into(),
    };

    let icon_layer = container(
        icon_text(IconName::MagnifyingGlass, icon_small)
            .style(theme.text_style(theme.colors().text_secondary)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(iced::Alignment::Start)
    .align_y(iced::Alignment::Center)
    .padding([0.0, xs]);

    let mut layers = Stack::new().push(input).push(icon_layer);

    if !value.is_empty() {
        let activate = on_clear.clone();
        let clear_button = iced_button(icon_text(IconName::X, icon_small))
            .padding(xxs)
            .style(theme.button_style(ButtonVariant::Ghost))
            .on_press(on_clear);
        let clear_button = focusable(
            clear_button,
            Some(activate),
            button_ring_radius(theme),
            theme,
        );
        let clear_layer = container(clear_button)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::Alignment::End)
            .align_y(iced::Alignment::Center)
            .padding([0.0, xs]);
        layers = layers.push(clear_layer);
    }

    container(layers)
        .width(Length::Fill)
        .center_y(Length::Fixed(theme.sizing().input_height))
        .into()
}

/// The `text_input` of [`search_field_with_keys`], with Up, Down, Escape and Enter
/// offered to the caller first while the input has focus.
struct SearchKeys<'a, Message> {
    content: Element<'a, Message>,
    on_key: OnSearchKey<'a, Message>,
}

impl<Message: Clone> Widget<Message, iced::Theme, iced::Renderer> for SearchKeys<'_, Message> {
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
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            if let Some(search_key) = SearchFieldKey::from_key(key, *modifiers) {
                let mut probe = FocusProbe::default();
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    &mut probe,
                );
                if probe.focused {
                    if let Some(message) = (self.on_key)(search_key) {
                        shell.publish(message);
                        shell.capture_event();
                        return;
                    }
                }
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
}

/// Masked password input with a show/hide eye toggle, Enter-to-submit and
/// an error (`invalid`) state.
///
/// `revealed` / `on_toggle` is a controlled-component pair, the same
/// convention as `selection::toggle`'s `on_toggle`: this crate never tracks
/// reveal state itself — the caller flips its own `revealed` bool when
/// `on_toggle` fires. `revealed` drives both the masking (`secure(!revealed)`)
/// and which glyph shows (`Eye` hidden / `EyeSlash` revealed). `on_toggle` is
/// a plain `Message` rather than a `Fn(bool) -> Message` closure because the
/// toggle is a real button (`iced_button`, like `icon_button` elsewhere in
/// this module), not a `Toggler` widget — buttons in this crate always emit
/// a fixed `on_press: Message`.
///
/// `toggle_label` is the caller-owned, localizable string (`impl
/// Into<String>` — same reasoning as `button_with_icon`'s `label`) shown in
/// a hover tooltip naming the eye button's *current* action (e.g. "Show
/// password" while hidden, "Hide password" while revealed). The eye button
/// is Tab-reachable like every named button here (see
/// [`eye_toggle_layer`]).
///
/// `on_submit` fires on Enter via `on_submit_maybe`, same as a bare
/// `text_input`. `invalid` applies the same border/tint error styling as
/// `text_field_validated`, via the shared `HyprnuxTheme::input_style`.
///
/// **Single-frame construction:** drawing two nested borders — the real
/// `text_input`'s own reactive (idle/hover/focus/invalid) border around
/// just the text box, *and* a separate wrapping `container` drawing a
/// second, static (invalid-only) border around the text box + eye button
/// together — would turn both `danger`-red at once while `invalid`,
/// rendering as two concentric red rings. `container::Style` has no
/// `Status` parameter in this iced version (checked against
/// `iced_widget-0.14.2/src/container.rs` — only `button`/`text_input`/
/// `toggler`/… get a `Status`), so a plain wrapping container can never
/// itself react to hover/focus; only the real `text_input` widget can. So
/// there is no second border at all, rather than picking one of the two to
/// keep: the `text_input` is stretched to `Length::Fill` so its own
/// layout box — and therefore its own reactive border — spans the *whole*
/// control, with its right-side padding widened to leave room for the eye
/// button; the button is then layered on top via `iced::widget::stack`
/// (`ButtonVariant::Ghost`, no border of its own) instead of sitting beside
/// the input in a `row`. The result is exactly one visible frame, and it is
/// the real `text_input::Status`-driven one — idle/hover/focus/invalid all
/// work, and `text_field_validated` (a single bare `text_input`) shares the
/// identical drawing path, so the two controls are visually consistent by construction.
#[allow(clippy::too_many_arguments)]
pub fn password_field<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
    revealed: bool,
    toggle_label: impl Into<String>,
    on_toggle: Message,
    on_submit: Option<Message>,
    invalid: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let input = text_input(placeholder, value)
        .on_input(on_change)
        .on_submit_maybe(on_submit)
        .style(theme.input_style(invalid));
    with_eye_toggle(input, revealed, toggle_label, on_toggle, theme)
}

/// Read-only password display with a working show/hide eye toggle — same
/// single-frame construction as [`password_field`] (the `text_input` itself
/// carries the reactive frame; the eye button is layered on top via `stack`,
/// never laid out beside it — see that function's doc for why), but with no
/// `on_input`/`on_submit`: there is nothing to type or submit, only an
/// already-known secret to reveal. For a saved credential shown back to the
/// user (e.g. a Wi-Fi password printed next to its QR code), where
/// [`password_field_disabled`]'s dimmed, non-interactive styling would be
/// the wrong signal — this field looks and reads exactly like a normal one,
/// it simply never becomes editable.
///
/// `revealed`/`on_toggle` is the same controlled-component pair as
/// `password_field`'s — see that function's doc.
pub fn password_field_read_only<'a, Message: Clone + 'a>(
    value: &str,
    revealed: bool,
    toggle_label: impl Into<String>,
    on_toggle: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let input = text_input("", value)
        .on_input_maybe(None::<fn(String) -> Message>)
        .style(theme.input_style(false));
    with_eye_toggle(input, revealed, toggle_label, on_toggle, theme)
}

/// The construction both eye-toggled fields share: `input` stretched over
/// the whole control (its own reactive frame is the one frame), masked
/// unless `revealed`, with room kept at its right edge for the eye button
/// layered on top ([`eye_toggle_layer`]), at `sizing.input_height`.
fn with_eye_toggle<'a, Message: Clone + 'a>(
    input: text_input::TextInput<'a, Message>,
    revealed: bool,
    toggle_label: impl Into<String>,
    on_toggle: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let xs = theme.spacing().xs;
    let input = input
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .padding(iced::Padding {
            top: xs,
            right: eye_toggle_inset(theme),
            bottom: xs,
            left: xs,
        })
        .secure(!revealed)
        .width(Length::Fill);
    let eye_layer = eye_toggle_layer(revealed, toggle_label, on_toggle, theme);

    container(iced::widget::stack![input, eye_layer])
        .width(Length::Fill)
        .center_y(Length::Fixed(theme.sizing().input_height))
        .into()
}

/// A visually disabled password field (no `on_input`/eye toggle), for
/// demoing/using the `Status::Disabled` styling — same convention as
/// `text_field_disabled`. `revealed` still controls masking, so both the
/// hidden and revealed disabled states can be shown.
pub fn password_field_disabled<'a, Message: Clone + 'a>(
    placeholder: &str,
    value: &str,
    revealed: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.input_style(false);
    fixed_height(
        text_input(placeholder, value)
            .on_input_maybe(None::<fn(String) -> Message>)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .padding(theme.spacing().xs)
            .secure(!revealed)
            .style(style),
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_field_reports_only_up_down_and_escape() {
        use keyboard::Key::{Character, Named};
        use keyboard::Modifiers;
        let plain = |key| SearchFieldKey::from_key(&key, Modifiers::empty());
        assert_eq!(plain(Named(key::Named::ArrowUp)), Some(SearchFieldKey::Up));
        assert_eq!(
            plain(Named(key::Named::ArrowDown)),
            Some(SearchFieldKey::Down)
        );
        assert_eq!(
            plain(Named(key::Named::Escape)),
            Some(SearchFieldKey::Escape)
        );
        assert_eq!(plain(Named(key::Named::Enter)), Some(SearchFieldKey::Enter));
        assert_eq!(plain(Named(key::Named::Tab)), None);
        assert_eq!(plain(Character("j".into())), None);
        let up = Named(key::Named::ArrowUp);
        assert_eq!(
            SearchFieldKey::from_key(&up, Modifiers::SHIFT),
            Some(SearchFieldKey::Up)
        );
        for held in [Modifiers::CTRL, Modifiers::ALT, Modifiers::LOGO] {
            assert_eq!(SearchFieldKey::from_key(&up, held), None);
            let enter = Named(key::Named::Enter);
            assert_eq!(SearchFieldKey::from_key(&enter, held), None);
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Changed(String),
        Clear,
        Key(SearchFieldKey),
    }

    /// A [`search_field_with_keys`] in a headless simulator.
    fn simulated(on_key: fn(SearchFieldKey) -> Option<Msg>) -> iced_test::Simulator<'static, Msg> {
        let theme = HyprnuxTheme::new(true);
        let field = search_field_with_keys(
            "Search",
            "",
            Msg::Changed,
            Msg::Clear,
            widget::Id::new("search"),
            on_key,
            &theme,
        );
        iced_test::simulator(field)
    }

    #[test]
    fn the_field_reports_its_keys_only_while_it_has_focus() {
        use key::Named::{ArrowDown, ArrowUp};
        let mut ui = simulated(|key| Some(Msg::Key(key)));
        ui.tap_key(ArrowDown);
        ui.click(widget::Id::new("search"))
            .expect("the field is on screen");
        ui.tap_key(ArrowDown);
        ui.tap_key(ArrowUp);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Msg::Key(SearchFieldKey::Down), Msg::Key(SearchFieldKey::Up)]
        );
    }

    #[test]
    fn a_key_the_caller_leaves_reaches_the_field() {
        use key::Named::{ArrowDown, Escape};
        let mut ui = simulated(|key| (key != SearchFieldKey::Escape).then_some(Msg::Key(key)));
        ui.click(widget::Id::new("search"))
            .expect("the field is on screen");
        // Escape is not taken, so the field blurs, and Down is no longer
        // reported.
        ui.tap_key(Escape);
        ui.tap_key(ArrowDown);
        assert_eq!(ui.into_messages().count(), 0);
    }

    #[test]
    fn enter_reaches_the_caller_while_the_field_has_focus() {
        use key::Named::Enter;
        let mut ui = simulated(|key| Some(Msg::Key(key)));
        ui.tap_key(Enter);
        ui.click(widget::Id::new("search"))
            .expect("the field is on screen");
        ui.tap_key(Enter);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Msg::Key(SearchFieldKey::Enter)]
        );
    }

    #[test]
    fn an_escape_the_caller_takes_keeps_the_focus() {
        use key::Named::{ArrowDown, Escape};
        let mut ui = simulated(|key| Some(Msg::Key(key)));
        ui.click(widget::Id::new("search"))
            .expect("the field is on screen");
        ui.tap_key(Escape);
        ui.tap_key(ArrowDown);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [
                Msg::Key(SearchFieldKey::Escape),
                Msg::Key(SearchFieldKey::Down)
            ]
        );
    }
}
