//! Pick lists and the dropdown trigger they share with the option picker.

use std::borrow::Borrow;

use iced::advanced::text::Alignment as TextAlignment;
use iced::alignment::Vertical;
use iced::widget::canvas::{self, Geometry, Stroke, Text as CanvasText};
use iced::widget::Canvas;
use iced::{
    border, mouse, Color, Element, Event, Font, Length, Point, Rectangle, Renderer, Size, Theme,
};

use crate::components::focus::focusable_trigger;
use crate::components::menu_button::{menu_panel, menu_row_width};
use crate::components::{MenuItem, Popover, PopoverAlign, PopoverTrigger};
use crate::icons::{IconName, PHOSPHOR_FONT};
use crate::internal::state_cache::StateCache;
use crate::internal::text_fade::{fade_width_for, fill_line_with_fade, line_width};
use crate::theme::{HyprnuxTheme, SurfaceLevel};

/// Themed dropdown/pick list for selecting from a list of options.
///
/// Equivalent to `pick_list_with_placeholder(options, selected, "Select…",
/// on_select, theme)` — kept as its own function, with this exact
/// signature, so every existing call site (the showcase's Form Controls/
/// Kitchen Sink pages, and any future `hyprnux-settings`/`hyprnux-droplet`
/// caller) keeps compiling and rendering unchanged; see
/// [`pick_list_with_placeholder`] for the localizable-placeholder form and
/// for how the control itself is actually built.
///
/// `options` takes anything that borrows as `[T]`, like
/// `iced::widget::pick_list` — a borrowed slice, or an owned
/// `Vec<T>` built in `view` (translated labels, for example). `options`
/// and `selected` are read once, while the menu rows are built, so neither
/// needs to outlive the returned element: `selected` can point into a local
/// (`current.as_ref()`), and a plain `None` still infers `T` from
/// `options`. A `&Vec<T>` does not coerce: pass `vec.as_slice()` or the
/// `Vec` itself.
pub fn pick_list<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    on_select: impl Fn(T) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: Clone + 'a,
{
    pick_list_with_placeholder(options, selected, "Select…", on_select, theme)
}

/// Same as [`pick_list`], but with a caller-owned placeholder shown while
/// `selected` is `None` — `impl Into<String>`, so a translated string built
/// in `view` works as well as a `&str`.
///
/// Built on [`Popover`] in [`PopoverTrigger::Click`] mode, reusing
/// `components::menu_button`'s row-list/panel machinery
/// ([`crate::components::menu_button::menu_panel`]) instead of
/// `iced_widget::pick_list` — that widget's dropdown menu has no style hook
/// of its own in this iced version (`iced_widget::overlay::menu`'s `Style`
/// is derived from the `Theme`, not settable through `pick_list::Style`, so
/// it always renders with iced's built-in default: an unstyled, effectively
/// transparent panel over whatever sits behind it). `theme.pick_list_style()`
/// (this crate's own style for that widget's *trigger* half) is not used
/// here; `hyprnux-settings` uses it directly, building its own
/// `iced_widget::pick_list` rather than calling this function.
///
/// The trigger is a single hand-drawn `canvas::Program` ([`TriggerProgram`])
/// rather than a real `Button`/`TextInput` — see that type's doc for why —
/// built from the exact same tokens `HyprnuxTheme::input_style`'s
/// `text_field` frame uses, so it reads as the same field control. The
/// dropdown itself is `menu_panel` with every row's `checked` set on the
/// currently-`selected` option (a leading checkmark, macOS pop-up-button
/// style, instead of `menu_button`'s optional leading icon) —
/// [`Popover::match_anchor_width`] pins its rendered width to the trigger's
/// own measured width, and [`Popover::flip_when_no_room`] opens it above the
/// trigger instead when there isn't room below. Long option lists scroll
/// with a fixed viewport height — see `menu_panel`'s own doc for the exact
/// row count and mechanics, shared with `menu_button`.
///
/// Bounds: `T: ToString + PartialEq + Clone`, and `Message: Clone` (this
/// crate's convention for anything that clones a `Message` into more than
/// one row's `on_select`).
pub fn pick_list_with_placeholder<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    placeholder: impl Into<String>,
    on_select: impl Fn(T) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: Clone + 'a,
{
    pick_list_impl(options, selected, placeholder, on_select, theme, false)
}

/// Same as [`pick_list`], but starts with its dropdown already open (see
/// [`Popover::force_open`]) instead of waiting for a click — the
/// `pick_list` counterpart to `components::menu_button_opened`, for the
/// showcase's `--open-select` QA flag to screenshot the panel
/// deterministically, with no live pointer needed.
pub fn pick_list_opened<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    on_select: impl Fn(T) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: Clone + 'a,
{
    pick_list_impl(options, selected, "Select…", on_select, theme, true)
}

/// A visually disabled [`pick_list`] — equivalent to
/// `pick_list_disabled_with_placeholder(options, selected, "Select…",
/// theme)`. Kept as its own function, mirroring [`pick_list`]'s own
/// default-placeholder wrapper, so a call site can switch a `pick_list`
/// call to its disabled counterpart by name alone, keeping the same
/// `options`/`selected` arguments — the `checkbox`/`checkbox_disabled`
/// convention ("drop the callback, keep the rest") applied to `pick_list`'s
/// own two-function shape. See [`pick_list_disabled_with_placeholder`] for
/// why `options` is unused here yet still part of the signature.
pub fn pick_list_disabled<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: 'a,
{
    pick_list_disabled_with_placeholder(options, selected, "Select…", theme)
}

/// Same as [`pick_list_disabled`], but with a caller-owned placeholder
/// shown while `selected` is `None` — the disabled counterpart to
/// [`pick_list_with_placeholder`].
///
/// Renders only [`themed_trigger_disabled`]'s dimmed field — no
/// [`Popover`], no menu, no `on_select`: unlike the live `pick_list`, a
/// disabled trigger never needs to build its dropdown at all, so `options`
/// is accepted (for the same call-site symmetry [`pick_list_disabled`]'s
/// doc explains) but only ever consulted for `T::to_string()` through
/// `selected` — never iterated. `Message` needs no `Clone` bound here
/// (unlike every interactive sibling in `form_controls`) because nothing is
/// ever published: there is no `on_select` to invoke and no overlay to
/// wire one through.
pub fn pick_list_disabled_with_placeholder<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    placeholder: impl Into<String>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: 'a,
{
    let _ = options.borrow();
    let label = selected
        .map(ToString::to_string)
        .unwrap_or_else(|| placeholder.into());
    let label_font = trigger_label_font(theme);
    themed_trigger_disabled(label, label_font, None, theme)
}

/// The width a [`pick_list`] of `options` needs to show its widest option
/// uncut, in the closed trigger and in the open menu, whole pixels. The
/// list itself fills the width it gets: give it this much when the row has
/// room, e.g. `share_row().lead(list, width)` with the label in
/// `give_way`. The placeholder is not counted. For `pick_list` only: a
/// `components::option_picker` trigger draws each option in its own font
/// and with its icon, which this does not count.
pub fn pick_list_natural_width<T: ToString>(
    options: impl Borrow<[T]>,
    theme: &HyprnuxTheme,
) -> f32 {
    let font = trigger_label_font(theme);
    let metrics = TriggerMetrics::of(theme);
    options
        .borrow()
        .iter()
        .map(|option| {
            let label = option.to_string();
            let trigger = metrics.width_for(line_width(&label, font, metrics.label_size));
            trigger.max(menu_row_width(&label, theme))
        })
        .fold(0.0, f32::max)
        .ceil()
}

#[allow(clippy::too_many_arguments)]
fn pick_list_impl<'a, T, Message>(
    options: impl Borrow<[T]>,
    selected: Option<&T>,
    placeholder: impl Into<String>,
    on_select: impl Fn(T) -> Message + 'a,
    theme: &HyprnuxTheme,
    force_open: bool,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    Message: Clone + 'a,
{
    let is_placeholder = selected.is_none();
    let label = selected
        .map(ToString::to_string)
        .unwrap_or_else(|| placeholder.into());
    // The trigger is a control showing the current value, not a menu row —
    // keep it in the resolved text family, not `theme.fonts().menu` (the
    // dropdown's own rows, via `menu_panel`, already use the menu family).
    let label_font = trigger_label_font(theme);
    let radius = theme.radii_for(SurfaceLevel::Regular);
    let trigger: Element<'a, Message> =
        themed_trigger(label, is_placeholder, label_font, None, theme);
    // Keyboard focus: Tab-reachable, ring-drawn, and
    // Enter/Space/ArrowDown open the panel — see `focusable_trigger`'s own
    // doc for why this can't just publish an "open" `Message` the way
    // `primitives::button`'s `Focusable::on_activate` does.
    let trigger: Element<'a, Message> = focusable_trigger(trigger, radius, theme);

    let items: Vec<MenuItem<Message>> = options
        .borrow()
        .iter()
        .map(|option| {
            let checked = selected.is_some_and(|current| current == option);
            MenuItem::new(None, option.to_string(), on_select(option.clone())).checked(checked)
        })
        .collect();
    // The menu's glass is labelled "pick-list-menu" (for logs); each open
    // menu keys its own textures by its widget instance.
    let panel = menu_panel(items, Length::Fill, radius, "pick-list-menu", theme);

    Popover::new(trigger, panel)
        .trigger(PopoverTrigger::Click)
        .align(PopoverAlign::Start)
        .match_anchor_width(true)
        .flip_when_no_room(true)
        .gap(theme.spacing().xxs)
        .force_open(force_open)
        .into()
}

/// The `canvas::Program` behind [`pick_list`]'s trigger — the field-like
/// control its dropdown opens from. Hand-drawn (border, fill, value/
/// placeholder text and a trailing caret, all in one `Frame`) rather than
/// built from `iced::widget::button`/`text_input`, for one reason:
/// [`Popover`]'s [`PopoverTrigger::Click`] mode toggles purely from
/// `cursor.is_over(layout.bounds())` on the *anchor's own* layout bounds
/// (`Popover::update`, unconditionally, before ever delegating to the
/// anchor widget itself — see that module's doc) — it needs no cooperation
/// at all from whatever the anchor happens to be. A real `Button` would
/// need an `on_press: Message` to avoid rendering itself as
/// `Status::Disabled` (dimmed, looking unclickable) exactly while nothing
/// is selected yet (`selected: None` — the placeholder case this trigger
/// must still look interactive for), and `pick_list`'s signature has no
/// spare `Message` to hand it: republishing `on_select(selected.clone())`
/// on every open would be a false "the user just re-picked this" signal,
/// wrong even when a value already is selected. A canvas program has
/// neither constraint — it tracks its own `hovered: bool` from raw
/// `CursorMoved`/`CursorLeft` events and never has to publish anything.
///
/// The frame drawn (fill, [`SurfaceLevel::Regular`] corner, idle/hover
/// border) is built from the exact tokens `HyprnuxTheme::input_style`'s
/// `text_field` frame uses (`internal::colors::glass_tint` +
/// `resolve_tier_alpha(Thick)` for the fill, `border_subtle`/
/// `border_emphasis` for idle/hover) — the same single frame as
/// `text_field`.
/// `iced::widget::button::Status` has no `Focused` variant in this iced
/// version (the same gap `components::lists::list_row_pressable`'s doc
/// already flags), and a canvas program has no notion of "focused" at all —
/// so there is no third, "stays lit while the dropdown is open" ring here,
/// only idle/hover. A real "opened" ring would need `Popover` to report its
/// internal open/closed state back out to the trigger's own style, which
/// would cost that type its domain-free "draws nothing, decided entirely by
/// caller/content" design (its own module doc) for this one caller's
/// benefit — left as a known, documented gap rather than done halfway.
///
/// Factored out of [`pick_list_impl`] so
/// `components::option_picker` — whose trigger must show the *current
/// option's own* label in that option's own `Font`, not always
/// `text_at_weight(regular)` — can build the exact same single-frame
/// control by passing whichever `label_font` it already resolved, instead
/// of duplicating this canvas program under a second name. `label_font` is
/// therefore the caller's to resolve (`pick_list_impl` always passes the
/// text family; `option_picker` passes the matched option's `Font` when it
/// has one).
///
/// **Long labels:** the label draws into a `label_area` that stops `gap` px
/// before the trailing [`IconName::CaretUpDown`] chevron and fades out over
/// its last [`fade_width_for`] px when it doesn't fit —
/// `crate::internal::text_fade::fill_line_with_fade`, the exact same fade
/// `components::option_picker`'s row list uses — so a long value (e.g. a
/// hardware adapter name from NetworkManager) never runs under the chevron.
/// A label that fits renders as a plain `frame.fill_text` (the helper falls
/// straight through to it in that case).
pub(crate) fn themed_trigger<'a, Message: 'a>(
    label: String,
    is_placeholder: bool,
    label_font: Font,
    leading: Option<OptionIcon>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let tint = theme.surface_tint_for(SurfaceLevel::Thick);
    let fill = Color::from_rgba(
        tint.r,
        tint.g,
        tint.b,
        theme.resolve_tier_alpha(SurfaceLevel::Thick),
    );

    let placeholder_ink = theme.placeholder_ink();
    let look = TriggerLook {
        fill,
        border_idle: colors.border_subtle,
        border_hover: colors.border_emphasis,
        ink: colors.text_primary,
        placeholder_ink,
        chevron_ink: placeholder_ink,
        leading_alpha: 1.0,
        interactive: true,
    };
    trigger_canvas(label, is_placeholder, label_font, leading, look, theme)
}

/// The trigger canvas both [`themed_trigger`] and
/// [`themed_trigger_disabled`] draw: one [`TriggerProgram`] in `look`.
fn trigger_canvas<'a, Message: 'a>(
    label: String,
    is_placeholder: bool,
    label_font: Font,
    leading: Option<OptionIcon>,
    look: TriggerLook,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let metrics = TriggerMetrics::of(theme);
    let program = TriggerProgram {
        label,
        leading,
        leading_size: theme.sizing().icon_medium,
        is_placeholder,
        look,
        radius: theme.radii_for(SurfaceLevel::Regular),
        label_font,
        label_size: metrics.label_size,
        icon_size: metrics.icon_size,
        padding: metrics.padding,
        gap: metrics.gap,
        cache: StateCache::default(),
    };
    Canvas::new(program)
        .width(Length::Fill)
        .height(Length::Fixed(theme.sizing().input_height))
        .into()
}

/// The right edge of [`TriggerProgram`]'s label area — `width` minus the
/// trailing chevron's own reserved space (`padding` before it, `icon_size`
/// for the glyph itself, `padding` again past the frame's own right edge —
/// the same right-aligned position `IconName::CaretUpDown` already draws
/// at) and `gap` px clear of it, so
/// the label's fade band never touches the icon. Clamped to `>= padding` —
/// a trigger narrower than the chevron's own reserved space would otherwise
/// invert the label area into a negative-width rectangle.
/// An icon shown before a `components::option_picker` row's label, and before the chosen
/// option's label in the closed trigger: an app icon as a decoded image or
/// SVG, or a Phosphor glyph. The caller resolves and loads it; the picker
/// only draws it, at `sizing.icon_medium`.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionIcon {
    Image(iced::widget::image::Handle),
    Svg(iced::widget::svg::Handle),
    Glyph(IconName),
}

impl OptionIcon {
    /// Draws the icon into the `size`-px square centered on `center`, in
    /// `ink` for a glyph; `opacity` fades it, whatever its kind (a disabled
    /// trigger).
    pub(crate) fn draw(
        &self,
        frame: &mut canvas::Frame,
        center: Point,
        size: f32,
        ink: Color,
        opacity: f32,
    ) {
        let square = Rectangle::new(
            Point::new(center.x - size / 2.0, center.y - size / 2.0),
            Size::new(size, size),
        );
        match self {
            OptionIcon::Image(handle) => {
                let mut image = iced::advanced::image::Image::new(handle.clone());
                image.opacity = opacity;
                frame.draw_image(square, image);
            }
            OptionIcon::Svg(handle) => {
                let mut svg = iced::advanced::svg::Svg::new(handle.clone());
                svg.opacity = opacity;
                frame.draw_svg(square, svg);
            }
            OptionIcon::Glyph(name) => frame.fill_text(CanvasText {
                content: name.codepoint().to_string(),
                position: center,
                size: size.into(),
                color: ink.scale_alpha(opacity),
                font: PHOSPHOR_FONT,
                align_x: TextAlignment::Center,
                align_y: Vertical::Center,
                ..CanvasText::default()
            }),
        }
    }
}

/// Draws `icon` (if any) at `x`, vertically centered in a trigger
/// `height` tall, and returns where the label starts: after the icon and
/// `gap`, or at `x` with none.
#[allow(clippy::too_many_arguments)]
fn leading_icon(
    frame: &mut canvas::Frame,
    icon: Option<&OptionIcon>,
    x: f32,
    size: f32,
    gap: f32,
    height: f32,
    ink: Color,
    opacity: f32,
) -> f32 {
    match icon {
        Some(icon) => {
            icon.draw(
                frame,
                Point::new(x + size / 2.0, height / 2.0),
                size,
                ink,
                opacity,
            );
            x + size + gap
        }
        None => x,
    }
}

pub(super) fn trigger_label_right(width: f32, padding: f32, icon_size: f32, gap: f32) -> f32 {
    (width - padding - icon_size - gap).max(padding)
}

/// The sizes a [`TriggerProgram`] lays its label and chevron out with: one
/// source for the trigger and [`pick_list_natural_width`].
#[derive(Debug, Clone, Copy)]
pub(super) struct TriggerMetrics {
    pub(super) label_size: f32,
    pub(super) icon_size: f32,
    pub(super) padding: f32,
    pub(super) gap: f32,
}

impl TriggerMetrics {
    pub(super) fn of(theme: &HyprnuxTheme) -> Self {
        Self {
            label_size: theme.typography().body,
            icon_size: theme.sizing().icon_small,
            padding: theme.spacing().sm,
            gap: theme.spacing().xs,
        }
    }

    /// The trigger width whose label area holds a `label_width`-px label
    /// exactly, the inverse of `Self::label_right`.
    fn width_for(self, label_width: f32) -> f32 {
        self.padding + label_width + self.gap + self.icon_size + self.padding
    }

    /// The right edge of the label area in a trigger `width` wide, see
    /// [`trigger_label_right`].
    #[cfg(test)]
    pub(super) fn label_right(self, width: f32) -> f32 {
        trigger_label_right(width, self.padding, self.icon_size, self.gap)
    }
}

/// The trigger's label font when the caller brings none of its own: the
/// text family, not the menu's (see [`pick_list_impl`]).
pub(super) fn trigger_label_font(theme: &HyprnuxTheme) -> Font {
    theme.text_at_weight(theme.typography().weights.regular)
}

/// A trigger's look in each of its two states (enabled and disabled): its
/// colors and whether it reacts to the pointer, so both states draw through
/// the same [`TriggerProgram`].
#[derive(Debug, Clone, Copy)]
struct TriggerLook {
    fill: Color,
    border_idle: Color,
    /// The border under the pointer; equal to `border_idle` when disabled.
    border_hover: Color,
    /// The chosen value's label.
    ink: Color,
    placeholder_ink: Color,
    chevron_ink: Color,
    /// How opaque a leading icon draws, in `ink`.
    leading_alpha: f32,
    /// Whether the pointer lights the border and shows a hand. A disabled
    /// trigger never hovers, never opens and never captures a click.
    interactive: bool,
}

struct TriggerProgram {
    label: String,
    /// The chosen option's icon, drawn before the label.
    leading: Option<OptionIcon>,
    leading_size: f32,
    is_placeholder: bool,
    look: TriggerLook,
    radius: f32,
    label_font: Font,
    label_size: f32,
    icon_size: f32,
    padding: f32,
    /// Gap left between the label's fade-out end and the chevron icon,
    /// `theme.spacing().xs`. See [`trigger_label_right`].
    gap: f32,
    cache: StateCache<TriggerState>,
}

/// Hover is the only interactive state a canvas program can offer here —
/// see [`TriggerProgram`]'s doc for why there's no third "opened" state.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct TriggerState {
    hovered: bool,
}

impl<Message> canvas::Program<Message> for TriggerProgram {
    type State = TriggerState;

    fn update(
        &self,
        state: &mut TriggerState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if self.look.interactive
            && matches!(
                event,
                Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
            )
        {
            let hovered = cursor.is_over(bounds);
            if state.hovered != hovered {
                state.hovered = hovered;
                return Some(canvas::Action::request_redraw());
            }
        }
        None
    }

    fn draw(
        &self,
        state: &TriggerState,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // `hovered` changes without a view rebuild, so the cache is keyed
        // on `state` (see `StateCache`).
        let geometry = self.cache.draw(renderer, bounds.size(), state, |frame| {
            let look = self.look;
            let border_color = if state.hovered {
                look.border_hover
            } else {
                look.border_idle
            };

            frame.fill(
                &canvas::Path::rounded_rectangle(
                    Point::ORIGIN,
                    bounds.size(),
                    border::radius(self.radius),
                ),
                look.fill,
            );
            frame.stroke(
                &canvas::Path::rounded_rectangle(
                    Point::new(0.5, 0.5),
                    Size::new(bounds.width - 1.0, bounds.height - 1.0),
                    border::radius(self.radius),
                ),
                Stroke::default().with_color(border_color).with_width(1.0),
            );

            let text_color = if self.is_placeholder {
                look.placeholder_ink
            } else {
                look.ink
            };
            // Fade the label out before it reaches the chevron
            // rather than letting it run underneath — see this struct's
            // own doc.
            let label_right =
                trigger_label_right(bounds.width, self.padding, self.icon_size, self.gap);
            let label_area = Rectangle::new(Point::ORIGIN, Size::new(label_right, bounds.height));
            let label_x = leading_icon(
                frame,
                self.leading.as_ref(),
                self.padding,
                self.leading_size,
                self.gap,
                bounds.height,
                look.ink,
                look.leading_alpha,
            );
            fill_line_with_fade(
                frame,
                label_area,
                CanvasText {
                    content: self.label.clone(),
                    position: Point::new(label_x, bounds.height / 2.0),
                    size: self.label_size.into(),
                    color: text_color,
                    font: self.label_font,
                    align_y: Vertical::Center,
                    ..CanvasText::default()
                },
                fade_width_for(self.label_size),
            );

            frame.fill_text(CanvasText {
                content: IconName::CaretUpDown.codepoint().to_string(),
                position: Point::new(bounds.width - self.padding, bounds.height / 2.0),
                size: self.icon_size.into(),
                color: look.chevron_ink,
                font: PHOSPHOR_FONT,
                align_x: TextAlignment::Right,
                align_y: Vertical::Center,
                ..CanvasText::default()
            });
        });

        vec![geometry]
    }

    fn mouse_interaction(
        &self,
        _state: &TriggerState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.look.interactive && cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// The disabled counterpart of [`themed_trigger`] —
/// [`pick_list_disabled`]/[`pick_list_disabled_with_placeholder`]'s field,
/// and `components::option_picker`'s trigger while its config's `disabled`
/// flag is set. The same [`TriggerProgram`], with no pointer interaction
/// (no hover, never opens, never captures a click) and colors dimmed to
/// match `HyprnuxTheme::input_style`'s own `Status::Disabled` treatment:
/// fill alpha scaled by `0.6`, value and chevron in `text_disabled`,
/// `border_subtle` left unscaled, a leading icon at half strength.
pub(crate) fn themed_trigger_disabled<'a, Message: 'a>(
    label: String,
    label_font: Font,
    leading: Option<OptionIcon>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let tint = theme.surface_tint_for(SurfaceLevel::Thick);
    let fill = Color::from_rgba(
        tint.r,
        tint.g,
        tint.b,
        theme.resolve_tier_alpha(SurfaceLevel::Thick) * 0.6,
    );
    let look = TriggerLook {
        fill,
        border_idle: colors.border_subtle,
        border_hover: colors.border_subtle,
        ink: colors.text_disabled,
        placeholder_ink: colors.text_disabled,
        chevron_ink: colors.text_disabled,
        leading_alpha: 0.5,
        interactive: false,
    };
    trigger_canvas(label, false, label_font, leading, look, theme)
}
