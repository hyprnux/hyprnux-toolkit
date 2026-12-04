use iced::keyboard::key;
use iced::widget::checkbox::Icon;
use iced::widget::text::{LineHeight, Shaping};
use iced::widget::{
    button as iced_button, column, container, row, text, Checkbox, Radio, Space, Stack,
};
use iced::{Border, Color, Element, Length};

use crate::components::focus::{focusable, focusable_trigger, Focusable};
use crate::icons::{icon_text, IconName, PHOSPHOR_FONT};
use crate::theme::{ButtonVariant, HyprnuxTheme, SurfaceLevel};

/// Selectable pill — used for filters, options (e.g. "8 watt", "12 watt").
pub fn chip<'a, Message: Clone + 'a>(
    label: &'a str,
    is_selected: bool,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let (variant, text_color) = if is_selected {
        (ButtonVariant::Primary, theme.colors().text_on_accent)
    } else {
        (ButtonVariant::Secondary, theme.colors().text_primary)
    };
    let btn_style = theme.button_style(variant);

    iced_button(
        text(label)
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(text_color)),
    )
    .padding([theme.spacing().xxs, theme.spacing().sm])
    .style(btn_style)
    .on_press(on_press)
    .into()
}

/// Row of selectable chips. `selected` is the index of the active chip (None for multi-select scenarios).
pub fn chip_group<'a, Message: Clone + 'a>(
    chips: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut chip_row = row![]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center);
    for c in chips {
        chip_row = chip_row.push(c);
    }
    chip_row.into()
}

/// An applied filter, value or tag the user can take away: a tinted pill
/// with its label and a ×. A press anywhere on it, `Enter`, `Space`,
/// `Backspace` or `Delete` sends `on_remove`. One Tab stop.
///
/// Lay a set of them out as siblings of one row (`chip_group`, or
/// `row(..).wrap()` to go onto a second line), [`add_chip`] last. iced
/// keeps widget state by position, so when the app drops the removed chip
/// from its list, the chip that takes its place keeps the focus: the next
/// chip, or the add chip after the last one. With no add chip, removing
/// the last chip leaves nothing focused. The focus follows the position,
/// not the chip: keep the chips in a stable order and add new ones at the
/// end, or a focused chip hands its focus to another filter.
///
/// The pill is opaque (the accent container over the window's tint), like
/// `install_button`'s compact pill, so its label reads the same on any
/// glass.
pub fn removable_chip<'a, Message: Clone + 'a>(
    label: &'a str,
    on_remove: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    removable_chip_focusable(label, on_remove, theme).into()
}

fn removable_chip_focusable<'a, Message: Clone + 'a>(
    label: &'a str,
    on_remove: Message,
    theme: &HyprnuxTheme,
) -> Focusable<'a, Message> {
    let fill = AccentPillFill::of(theme);
    let colors = theme.colors();
    let radius = theme.radii().pill;
    let content = row![
        text(label)
            .font(theme.text_at_weight(theme.typography().weights.medium))
            .size(theme.typography().body)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(colors.text_primary)),
        // At caption size, the × stays quieter than the label.
        icon_text(IconName::X, theme.typography().caption)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(colors.text_secondary)),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);
    let pill = iced_button(container(content).center_y(Length::Fill))
        .height(theme.sizing().control_height)
        .padding([0.0, theme.spacing().sm])
        .style(move |_theme, status| fill.style(status, radius))
        .on_press(on_remove.clone());

    let removes = on_remove.clone();
    Focusable::new(pill, radius, theme)
        .on_activate(on_remove)
        .on_key(move |key| removes_chip(key).then(|| removes.clone()))
}

/// Whether `key` removes a focused [`removable_chip`], beyond `Enter` and
/// `Space`: `Backspace` and `Delete`, the keys that erase in a text field.
fn removes_chip(key: &key::Key) -> bool {
    matches!(
        key,
        key::Key::Named(key::Named::Backspace | key::Named::Delete)
    )
}

/// The opaque accent-tinted pill of a [`removable_chip`] and an active
/// [`menu_trigger`], at rest, hovered and pressed.
#[derive(Debug, Clone, Copy)]
struct AccentPillFill {
    rest: Color,
    hover: Color,
    pressed: Color,
    border: Color,
}

impl AccentPillFill {
    fn of(theme: &HyprnuxTheme) -> Self {
        use crate::contrast::composite;
        let colors = theme.colors();
        let rest = composite(colors.accent_container, theme.opaque_base());
        Self {
            rest,
            hover: composite(colors.hover_overlay, rest),
            pressed: composite(colors.pressed_overlay, rest),
            border: Color {
                a: crate::tokens::chip::REMOVABLE_BORDER_ALPHA,
                ..colors.accent
            },
        }
    }

    fn style(self, status: iced_button::Status, radius: f32) -> iced_button::Style {
        let background = match status {
            iced_button::Status::Hovered => self.hover,
            iced_button::Status::Pressed => self.pressed,
            _ => self.rest,
        };
        iced_button::Style {
            background: Some(iced::Background::Color(background)),
            border: Border {
                color: self.border,
                width: 1.0,
                radius: radius.into(),
            },
            ..iced_button::Style::default()
        }
    }
}

/// The pill a menu or a floating panel opens from: `prefix` in secondary
/// text, `value`, an optional count badge and a caret ("Sort: A–Z ▾",
/// "Filters ① ▾"). `prefix` is shown as given ("Sort:", "Trier :").
/// `active` tints it with the accent, for a filter in effect or a choice
/// away from the default.
///
/// A Tab stop that takes `Enter`, `Space` and `ArrowDown` without sending
/// anything: the [`crate::components::menu_button`](fn@crate::components::menu_button) or
/// [`crate::components::popover_panel`] it is given to opens on them, as on
/// a press.
///
/// [`crate::components::popover_panel`]: fn@crate::components::popover_panel
pub fn menu_trigger<'a, Message: Clone + 'a>(
    prefix: Option<&'a str>,
    value: &'a str,
    count: Option<u32>,
    active: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    menu_trigger_impl(None, prefix, Some(value), count, active, theme)
}

/// [`menu_trigger`] with a leading `icon` (a funnel for filters).
pub fn menu_trigger_with_icon<'a, Message: Clone + 'a>(
    icon: IconName,
    prefix: Option<&'a str>,
    value: &'a str,
    count: Option<u32>,
    active: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    menu_trigger_impl(Some(icon), prefix, Some(value), count, active, theme)
}

/// [`menu_trigger_with_icon`] folded to its icon, its count and its caret:
/// the compact form a `components::list_header_folding` falls back to when
/// the labels don't fit.
pub fn menu_trigger_compact<'a, Message: Clone + 'a>(
    icon: IconName,
    count: Option<u32>,
    active: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    menu_trigger_impl(Some(icon), None, None, count, active, theme)
}

fn menu_trigger_impl<'a, Message: Clone + 'a>(
    icon: Option<IconName>,
    prefix: Option<&'a str>,
    value: Option<&'a str>,
    count: Option<u32>,
    active: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = *theme.colors();
    let label_size = theme.typography().body;
    let medium = theme.text_at_weight(theme.typography().weights.medium);
    let regular = theme.fonts().text;
    let badge = count.map(crate::primitives::count_text);
    let content = || -> Element<'a, Message> {
        let mut parts = row![]
            .spacing(theme.spacing().xs)
            .align_y(iced::Alignment::Center);
        if let Some(icon) = icon {
            parts = parts.push(
                icon_text(icon, theme.sizing().icon_small)
                    .line_height(LineHeight::Relative(1.0))
                    .style(theme.text_style(colors.text_primary)),
            );
        }
        let mut words = row![].spacing(theme.spacing().xxs);
        if let Some(prefix) = prefix {
            words = words.push(
                text(prefix)
                    .font(regular)
                    .size(label_size)
                    .line_height(LineHeight::Relative(1.0))
                    .style(theme.text_style(colors.text_secondary)),
            );
        }
        if let Some(value) = value {
            words = words.push(
                text(value)
                    .font(medium)
                    .size(label_size)
                    .line_height(LineHeight::Relative(1.0))
                    .style(theme.text_style(colors.text_primary)),
            );
        }
        if prefix.is_some() || value.is_some() {
            parts = parts.push(words);
        }
        if let Some(badge) = &badge {
            parts = parts.push(crate::primitives::count_badge(badge, theme));
        }
        parts
            .push(
                icon_text(IconName::CaretDown, theme.typography().caption)
                    .line_height(LineHeight::Relative(1.0))
                    .style(theme.text_style(colors.text_secondary)),
            )
            .into()
    };

    // iced draws a container with no status: the hovered look is a second
    // pill shown over the first while the pointer is on it.
    let radius = theme.radii().pill;
    let styles = MenuTriggerStyles::of(active, radius, theme);
    let pill = |style: container::Style| {
        container(content())
            .padding([0.0, theme.spacing().sm])
            .center_y(Length::Fixed(theme.sizing().control_height))
            .style(move |_theme: &iced::Theme| style)
    };
    let look = iced::widget::hover(pill(styles.rest), pill(styles.hover));
    focusable_trigger(look, radius, theme)
}

/// A switch that is a pill (« ☆ Picked by the editors »), for a setting
/// that sits in a toolbar rather than in a settings row: a small switch,
/// `icon` and `label`. On, the pill takes the accent, as an active
/// [`menu_trigger`] does, and the icon the accent ink; the switch's
/// position tells it too. A press anywhere, `Enter` or `Space` sends
/// `on_toggle(!on)`. One Tab stop; `tooltip`, when given, shows on hover.
pub fn toggle_pill<'a, Message: Clone + 'a>(
    icon: IconName,
    label: &'a str,
    on: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    tooltip: Option<&'a str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_pill_impl(icon, label, on, Some(on_toggle(!on)), tooltip, theme)
}

/// [`toggle_pill`] that can't be used: dimmed, no press, not a Tab stop.
pub fn toggle_pill_disabled<'a, Message: Clone + 'a>(
    icon: IconName,
    label: &'a str,
    on: bool,
    tooltip: Option<&'a str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    toggle_pill_impl(icon, label, on, None, tooltip, theme)
}

fn toggle_pill_impl<'a, Message: Clone + 'a>(
    icon: IconName,
    label: &'a str,
    on: bool,
    toggled: Option<Message>,
    tooltip: Option<&'a str>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = *theme.colors();
    let enabled = toggled.is_some();
    let (label_ink, icon_ink) = match (enabled, on) {
        (false, _) => (colors.text_disabled, colors.text_disabled),
        (true, true) => (colors.text_primary, theme.accent_text()),
        (true, false) => (colors.text_primary, colors.text_secondary),
    };
    // The switch draws its own on/off; the pill takes the press, so the
    // switch has none of its own and keeps its enabled look.
    let switch_style = theme.toggler_style();
    let switch = iced::widget::toggler(on)
        .size(theme.sizing().toggle_size * crate::tokens::chip::TOGGLE_PILL_SWITCH)
        .style(move |t, status| {
            let status = match status {
                iced::widget::toggler::Status::Disabled { is_toggled } if enabled => {
                    iced::widget::toggler::Status::Active { is_toggled }
                }
                status => status,
            };
            switch_style(t, status)
        });
    let content = row![
        switch,
        icon_text(icon, theme.sizing().icon_small)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(icon_ink)),
        text(label)
            .font(theme.text_at_weight(theme.typography().weights.medium))
            .size(theme.typography().body)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(label_ink)),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);

    let radius = theme.radii().pill;
    let styles = MenuTriggerStyles::of(on && enabled, radius, theme);
    let pill = iced_button(container(content).center_y(Length::Fill))
        .height(theme.sizing().control_height)
        .padding([0.0, theme.spacing().sm])
        .style(move |_theme, status| {
            let look = match status {
                iced_button::Status::Hovered | iced_button::Status::Pressed => styles.hover,
                _ => styles.rest,
            };
            iced_button::Style {
                background: look.background,
                border: look.border,
                ..iced_button::Style::default()
            }
        })
        .on_press_maybe(toggled.clone());
    let pill: Element<'a, Message> = Focusable::new(pill, radius, theme)
        .on_activate_maybe(toggled)
        .into();
    match tooltip {
        Some(tip) => crate::components::tooltip::tooltip(
            pill,
            tip,
            crate::components::tooltip::TooltipPosition::Bottom,
            theme,
        ),
        None => pill,
    }
}

/// A [`menu_trigger`]'s pill at rest and hovered: the secondary button's
/// fill and border, or the accent pill once `active`.
#[derive(Debug, Clone, Copy)]
struct MenuTriggerStyles {
    rest: container::Style,
    hover: container::Style,
}

impl MenuTriggerStyles {
    fn of(active: bool, radius: f32, theme: &HyprnuxTheme) -> Self {
        let pill = |background: Color, border: Color| container::Style {
            background: Some(background.into()),
            border: Border {
                color: border,
                width: 1.0,
                radius: radius.into(),
            },
            ..container::Style::default()
        };
        if active {
            let fill = AccentPillFill::of(theme);
            return Self {
                rest: pill(fill.rest, fill.border),
                hover: pill(fill.hover, fill.border),
            };
        }
        let secondary = theme.button_style(ButtonVariant::Secondary);
        let iced_theme = theme.iced_theme();
        let of = |status| {
            let style = secondary(&iced_theme, status);
            let background = match style.background {
                Some(iced::Background::Color(color)) => color,
                _ => Color::TRANSPARENT,
            };
            pill(background, style.border.color)
        };
        Self {
            rest: of(iced_button::Status::Active),
            hover: of(iced_button::Status::Hovered),
        }
    }
}

/// The pill that adds one more [`removable_chip`] ("+ Add filter"): a +,
/// `label` in secondary text and a dashed outline, with no fill until
/// hovered. A press, `Enter` or `Space` sends `on_press`. One Tab stop.
pub fn add_chip<'a, Message: Clone + 'a>(
    label: &'a str,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    add_chip_focusable(label, on_press, theme).into()
}

fn add_chip_focusable<'a, Message: Clone + 'a>(
    label: &'a str,
    on_press: Message,
    theme: &HyprnuxTheme,
) -> Focusable<'a, Message> {
    let colors = theme.colors();
    let radius = theme.radii().pill;
    let ink = colors.text_secondary;
    let content = row![
        icon_text(IconName::Plus, theme.typography().body)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(ink)),
        text(label)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .line_height(LineHeight::Relative(1.0))
            .style(theme.text_style(ink)),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center);
    let (hover, pressed) = (colors.hover_overlay, colors.pressed_overlay);
    let pill = iced_button(container(content).center_y(Length::Fill))
        .height(theme.sizing().control_height)
        .padding([0.0, theme.spacing().sm])
        .style(move |_theme, status| iced_button::Style {
            background: match status {
                iced_button::Status::Hovered => Some(hover.into()),
                iced_button::Status::Pressed => Some(pressed.into()),
                _ => None,
            },
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..iced_button::Style::default()
        })
        .on_press(on_press.clone());
    // iced draws no dashed border: the outline is a canvas over the pill,
    // which leaves every event to the button under it.
    let outline = iced::widget::canvas(DashedOutline {
        color: colors.border_emphasis,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    Focusable::new(
        Stack::with_children([pill.into(), outline.into()]),
        radius,
        theme,
    )
    .on_activate(on_press)
}

/// [`add_chip`]'s dashed pill outline, one px inside its bounds.
struct DashedOutline {
    color: Color,
}

impl<Message> iced::widget::canvas::Program<Message> for DashedOutline {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, LineDash, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let size = iced::Size::new(bounds.width - 1.0, bounds.height - 1.0);
        let radius = size.height.min(size.width) / 2.0;
        frame.stroke(
            &Path::rounded_rectangle(iced::Point::new(0.5, 0.5), size, radius.into()),
            Stroke {
                line_dash: LineDash {
                    segments: &crate::tokens::chip::ADD_DASH,
                    offset: 0,
                },
                ..Stroke::default().with_color(self.color).with_width(1.0)
            },
        );
        vec![frame.into_geometry()]
    }
}

/// Icon + label mode selector (e.g. Auto / Day / Night).
/// Each item is `(Option<IconName>, label, is_active, on_press)`.
///
/// **Keyboard focus:** the whole control is one Tab stop, not one per
/// segment — the native `role="radiogroup"`/macOS segmented-control
/// convention (a segmented control *is* a horizontal radio group
/// visually). See [`selection_group_focus`]'s doc for the
/// shared mechanism this and [`radio_group`] both build on: ←/→/↑/↓ move
/// (and immediately publish) the active segment, wrapping at both ends, and
/// the focus ring surrounds whichever segment is currently active rather
/// than the whole row.
///
/// **No active option** (a stored value matching none of them): nothing is
/// filled, the ring surrounds the whole control, and the first arrow
/// selects the first option (→/↓) or the last (←/↑).
pub fn segmented_control<'a, Message: Clone + 'a>(
    items: Vec<(Option<IconName>, impl Into<String>, bool, Message)>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    segmented_control_sized(items, SegmentedSize::Regular, theme)
}

/// A [`segmented_control`]'s size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SegmentedSize {
    /// Joined segments, the active one filled with the accent: a form
    /// field's control.
    #[default]
    Regular,
    /// Separate, smaller buttons `spacing().sm` apart (padding `[xxs,
    /// xs]`), the active one `Secondary`: an inline control inside a row
    /// or an entry, where an accent fill would be too loud.
    Compact,
}

impl SegmentedSize {
    fn padding(self, theme: &HyprnuxTheme) -> [f32; 2] {
        match self {
            Self::Regular => [theme.spacing().xs, theme.spacing().sm],
            Self::Compact => [theme.spacing().xxs, theme.spacing().xs],
        }
    }

    fn spacing(self, theme: &HyprnuxTheme) -> f32 {
        match self {
            Self::Regular => 0.0,
            Self::Compact => theme.spacing().sm,
        }
    }

    fn active(self) -> ButtonVariant {
        match self {
            Self::Regular => ButtonVariant::Primary,
            Self::Compact => ButtonVariant::Secondary,
        }
    }
}

/// [`segmented_control`] at `size` ([`SegmentedSize`]): the same single
/// Tab stop and arrow keys at either size.
pub fn segmented_control_sized<'a, Message: Clone + 'a>(
    items: Vec<(Option<IconName>, impl Into<String>, bool, Message)>,
    size: SegmentedSize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let len = items.len();
    let selected = items.iter().position(|(_, _, is_active, _)| *is_active);
    // Cloned out before the loop below consumes `items` — the arrow-key
    // handler needs every segment's own `on_press` message available after
    // the row itself has been built (see `selection_group_focus`'s doc).
    let messages: Vec<Message> = items
        .iter()
        .map(|(_, _, _, message)| message.clone())
        .collect();

    let segment_row = segment_row(
        items
            .into_iter()
            .map(|(icon, label, is_active, on_press)| (icon, label, is_active, Some(on_press))),
        false,
        size,
        theme,
    );

    // No extra `container()` wrapper here: `draw()` below
    // finds the segment to ring via `layout.children().nth(selected)`, which
    // only lines up with the segments themselves when `content`'s own
    // top-level widget IS the row — wrapping it in a container inserts an
    // extra layout node whose only "child" is the row as a whole, so the
    // ring would land on the entire row (selected == 0) or not draw at all
    // (selected >= 1) instead of surrounding one segment.
    let content: Element<'a, Message> = segment_row.into();
    selection_group_focus(
        content,
        selected,
        len,
        move |idx| messages[idx].clone(),
        theme,
    )
}

/// Builds [`segmented_control`]'s row of segment buttons — shared with
/// [`segmented_control_disabled`] so both have exactly the same padding,
/// spacing and geometry. A segment whose `on_press` is `None` is a
/// `Status::Disabled` iced button (the active one gets Primary's disabled
/// accent, inactive ones Ghost's disabled look); `disabled` additionally
/// forces every segment's icon and label ink to `text_disabled`.
fn segment_row<'a, Message: Clone + 'a>(
    items: impl IntoIterator<Item = (Option<IconName>, impl Into<String>, bool, Option<Message>)>,
    disabled: bool,
    size: SegmentedSize,
    theme: &HyprnuxTheme,
) -> iced::widget::Row<'a, Message> {
    let mut segment_row = row![]
        .spacing(size.spacing(theme))
        .align_y(iced::Alignment::Center);

    for (icon, label, is_active, on_press) in items {
        let variant = if is_active {
            size.active()
        } else {
            ButtonVariant::Ghost
        };
        let text_color = if disabled {
            theme.colors().text_disabled
        } else if variant == ButtonVariant::Primary {
            theme.colors().text_on_accent
        } else {
            theme.colors().text_primary
        };
        let btn_style = theme.button_style(variant);

        let mut content = row![]
            .spacing(theme.spacing().xxs)
            .align_y(iced::Alignment::Center);
        if let Some(icon_name) = icon {
            content = content.push(
                icon_text(icon_name, theme.sizing().icon_small).style(theme.text_style(text_color)),
            );
        }
        // A segment never wraps: a label too long for its row shows whole
        // on one line (the caller picks another control when the row can't
        // hold it, see `components::first_fit`).
        content = content.push(
            text(label.into())
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(text_color))
                .wrapping(text::Wrapping::None),
        );

        segment_row = segment_row.push(
            iced_button(content)
                .padding(size.padding(theme))
                .style(btn_style)
                .on_press_maybe(on_press),
        );
    }
    segment_row
}

/// A visually disabled [`segmented_control`]: the same row, padding and
/// spacing (so it takes the same footprint), every segment a button with no
/// `on_press` — iced then styles it `Status::Disabled`, so the active segment
/// keeps a dimmed accent fill and the others a dimmed ghost — with icon and
/// label ink `text_disabled`. Items are `(icon, label, is_active)`: no
/// `Message` per segment. Not a Tab stop: it is deliberately not wrapped in
/// [`selection_group_focus`] (whose wrapper adds no size of its own — it only
/// draws the ring — so both forms measure the same).
pub fn segmented_control_disabled<'a, Message: Clone + 'a>(
    items: Vec<(Option<IconName>, impl Into<String>, bool)>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    segmented_control_disabled_sized(items, SegmentedSize::Regular, theme)
}

/// [`segmented_control_disabled`] at `size` ([`SegmentedSize`]).
pub fn segmented_control_disabled_sized<'a, Message: Clone + 'a>(
    items: Vec<(Option<IconName>, impl Into<String>, bool)>,
    size: SegmentedSize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    segment_row(
        items
            .into_iter()
            .map(|(icon, label, is_active)| (icon, label, is_active, None::<Message>)),
        true,
        size,
        theme,
    )
    .into()
}

/// Which way an arrow key moves the selection — `Right`/`Down` to the next
/// option, `Left`/`Up` to the previous, matching every arrow regardless of
/// the group's own orientation (the WAI-ARIA radiogroup pattern lists all
/// four interchangeably, since a screen-reader user may use either pair
/// regardless of visual layout). Any other key is `None`.
fn selection_arrow_delta(key: &key::Key) -> Option<i32> {
    match key {
        key::Key::Named(key::Named::ArrowRight | key::Named::ArrowDown) => Some(1),
        key::Key::Named(key::Named::ArrowLeft | key::Named::ArrowUp) => Some(-1),
        _ => None,
    }
}

/// `current + delta`, wrapped into `0..len` — pure, unit-tested. Wrapping
/// (not clamping) is the deliberate choice: it's the WAI-ARIA/macOS
/// radio-group convention (arrowing past the last option selects the
/// first, and vice versa), and it also means a valid `current < len` never
/// needs a separate "already at the end" no-op case. `len == 0` returns `0`
/// defensively (no caller here ever has an empty group in practice).
/// [`selection_step`] from an optional selection: with none, a forward
/// arrow lands on the first option and a backward one on the last.
fn first_step(current: Option<usize>, delta: i32, len: usize) -> usize {
    match current {
        Some(current) => selection_step(current, delta, len),
        None if delta > 0 => 0,
        None => len.saturating_sub(1),
    }
}

fn selection_step(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as i32;
    (current as i32 + delta).rem_euclid(len) as usize
}

/// Builds the shared one-Tab-stop wrapper for an N-option selector whose
/// *options* are already drawn by `content` (a `row!`/`column!` this
/// wraps) — [`segmented_control`]'s and [`radio_group`]/
/// [`radio_group_horizontal`]'s shared keyboard-focus mechanism (macOS/ARIA
/// "radio group" behavior: the whole group is one stop, arrow keys move
/// *and immediately publish* the selection, wrapping at both ends). The
/// keyboard-focus ring surrounds whichever option is currently selected,
/// not the group's own outer bounds — [`Focusable::ring_around_child`] —
/// combined with [`Focusable::on_key`] for the arrow-key stepping (this
/// control has no `Enter`/`Space` activation of its own — arrowing *is* the
/// selection). Both are generic `Focusable` features, so no widget of its
/// own is needed for the one ring-target difference — see
/// `components::focus`'s own module doc and `Focusable::ring_around_child`'s
/// doc.
///
/// `content`'s own top-level widget must lay its options out as direct
/// children in `selected`'s order (a `row!`/`column!` of them, exactly what
/// [`segmented_control`]/[`radio_group`]/[`radio_group_horizontal`] build) —
/// `Focusable::draw` finds the option to ring by indexing
/// `layout.children()`.
///
/// `len == 0` leaves the returned [`Focusable`] with no key handler at all
/// (and no `on_activate` either), which is what makes it a transparent,
/// non-focusable passthrough — `Focusable`'s own "disabled controls are
/// skipped by traversal" rule (see its doc) — an empty group is never a
/// Tab stop.
fn selection_group_focus<'a, Message: Clone + 'a>(
    content: Element<'a, Message>,
    selected: Option<usize>,
    len: usize,
    on_select: impl Fn(usize) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let radius = theme.radii_for(SurfaceLevel::Regular);
    // With nothing selected, the ring surrounds the whole group.
    let mut group = Focusable::new(content, radius, theme);
    if let Some(selected) = selected {
        group = group.ring_around_child(selected);
    }

    if len > 0 {
        group = group.on_key(move |key| {
            let delta = selection_arrow_delta(key)?;
            let next = first_step(selected, delta, len);
            // Only republish when the selection actually changed —
            // `Focusable::update`'s own `KeyAction::RunKeyHandler` doc: a
            // handler returning `None` doesn't capture the key either, so a
            // single-option group's wrap-to-self arrow press is left
            // uncaptured (a corner case with nothing above these controls
            // in the tree that would react to a bare arrow key anyway).
            (Some(next) != selected).then(|| on_select(next))
        });
    }

    group.into()
}

/// Localizable copy for [`theme_toggle`]. `Default` reproduces today's
/// English strings exactly, so `theme_toggle` (which delegates to
/// [`theme_toggle_with_labels`] under the hood) keeps its English output
/// with zero call-site changes. A caller doing i18n builds one with
/// translated strings — `ThemeToggleLabels::new("Clair", "Sombre",
/// "Thème du système")` or the struct literal — and renders through
/// `theme_toggle_with_labels` instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeToggleLabels {
    /// Shown while dark mode is active (the toggle offers to switch to light).
    pub light: String,
    /// Shown while light mode is active (the toggle offers to switch to dark).
    pub dark: String,
    /// Shown while the window has its own theme
    /// (`HyprnuxTheme::window_theme`): the toggle offers to go back to the
    /// desktop's.
    pub system: String,
}

impl ThemeToggleLabels {
    pub fn new(
        light: impl Into<String>,
        dark: impl Into<String>,
        system: impl Into<String>,
    ) -> Self {
        Self {
            light: light.into(),
            dark: dark.into(),
            system: system.into(),
        }
    }
}

impl Default for ThemeToggleLabels {
    fn default() -> Self {
        Self::new("Light", "Dark", "System theme")
    }
}

/// Sun/Moon toggle switch for light/dark mode, in today's English —
/// equivalent to `theme_toggle_with_labels(is_dark, on_toggle,
/// &ThemeToggleLabels::default(), theme)`. Kept as its own function so every
/// existing call site keeps compiling unchanged; see
/// [`theme_toggle_with_labels`] for the localizable form.
pub fn theme_toggle<'a, Message: Clone + 'a>(
    is_dark: bool,
    on_toggle: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    theme_toggle_with_labels(is_dark, on_toggle, &ThemeToggleLabels::default(), theme)
}

/// Sun/Moon toggle switch for light/dark mode, with caller-supplied copy
/// for the "Light"/"Dark"/"System theme" text (e.g. a French page passing
/// `ThemeToggleLabels::new("Clair", "Sombre", "Thème du système")`).
/// `labels` is read once to build the button — the strings are cloned into
/// the returned element, so `labels` itself doesn't need to outlive it.
pub fn theme_toggle_with_labels<'a, Message: Clone + 'a>(
    is_dark: bool,
    on_toggle: Message,
    labels: &ThemeToggleLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    // While the window has its own theme, the switch says so — a
    // filled button, its icon in the accent — and offers the way back to
    // the desktop's.
    let own_theme = theme.window_theme().is_some();
    let (icon, label) = match (own_theme, is_dark) {
        (true, _) => (IconName::ArrowCounterClockwise, labels.system.clone()),
        (false, true) => (IconName::SunDim, labels.light.clone()),
        (false, false) => (IconName::Moon, labels.dark.clone()),
    };
    let colors = theme.colors();
    let (icon_ink, label_ink, variant) = if own_theme {
        (colors.accent, colors.text_primary, ButtonVariant::Secondary)
    } else {
        (
            colors.text_primary,
            colors.text_secondary,
            ButtonVariant::Ghost,
        )
    };
    let btn_style = theme.button_style(variant);

    iced_button(
        row![
            icon_text(icon, theme.sizing().icon_medium).style(theme.text_style(icon_ink)),
            text(label)
                .font(theme.fonts().small)
                .size(theme.typography().caption)
                .style(theme.text_style(label_ink)),
        ]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center),
    )
    .padding([theme.spacing().xs, theme.spacing().sm])
    .width(Length::Fill)
    .style(btn_style)
    .on_press(on_toggle)
    .into()
}

/// The box size of every checkbox here.
const CHECKBOX_SIZE: f32 = 18.0;

/// The check glyph iced draws inside the box while `is_checked` — Phosphor's
/// `Check` in place of iced's own built-in checkmark icon font, matching
/// every other icon surface in this crate.
fn check_icon() -> Icon<iced::Font> {
    Icon {
        font: PHOSPHOR_FONT,
        code_point: IconName::Check.codepoint(),
        size: None,
        line_height: LineHeight::default(),
        shaping: Shaping::default(),
    }
}

/// Checkbox with an inline label. 18px box, `radii().small` corner, accent
/// fill + Phosphor `Check` glyph when checked — see `theme.checkbox_style()`
/// for the full idle/hover/disabled color matrix.
///
/// **Keyboard focus:** wrapped in `components::focus::focusable` —
/// `iced::widget::checkbox::Status` has no `Focused` variant of its own
/// (only `text_input`/`text_editor` implement the focus operation in this
/// iced version), but `Checkbox` is a real `Element`, so the crate-wide
/// wrapper applies exactly the way it does to `toggle`/`switch`.
/// `Space`/`Enter` both toggle while focused (the same pair every other
/// focusable control here accepts, not just the native `Space`-only
/// checkbox convention — see `components::focus`'s own doc).
pub fn checkbox<'a, Message: Clone + 'a>(
    label: &'a str,
    checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let activate = on_toggle(!checked);
    let checkbox = Checkbox::new(checked)
        .label(label)
        .on_toggle(on_toggle)
        .size(CHECKBOX_SIZE)
        .spacing(theme.spacing().xs)
        .text_size(theme.typography().body)
        .font(theme.fonts().text)
        .icon(check_icon())
        .style(theme.checkbox_style());
    focusable(checkbox, Some(activate), theme.radii().small, theme)
}

/// A visually disabled checkbox (no `on_toggle`), for demoing/using
/// `checkbox::Status::Disabled` — mirrors `toggle_disabled`/
/// `text_field_disabled`'s `on_*_maybe(None)` convention.
pub fn checkbox_disabled<'a, Message: Clone + 'a>(
    label: &'a str,
    checked: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Checkbox::new(checked)
        .label(label)
        .on_toggle_maybe(None::<fn(bool) -> Message>)
        .size(CHECKBOX_SIZE)
        .spacing(theme.spacing().xs)
        .text_size(theme.typography().body)
        .font(theme.fonts().text)
        .icon(check_icon())
        .style(theme.checkbox_style())
        .into()
}

/// A bare checkbox with no label, sized as a `list_row`/`grouped_list`
/// trailing control — the row itself already renders the title/description,
/// so the checkbox here carries only the check state. Focusable, same as
/// [`checkbox`] — see that function's doc.
pub fn checkbox_row<'a, Message: Clone + 'a>(
    checked: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let activate = on_toggle(!checked);
    let checkbox = Checkbox::new(checked)
        .on_toggle(on_toggle)
        .size(CHECKBOX_SIZE)
        .icon(check_icon())
        .style(theme.checkbox_style());
    focusable(checkbox, Some(activate), theme.radii().small, theme)
}

/// A checkbox's look with no input of its own, for a row that is
/// itself the click target ([`crate::components::checklist_row`]): the real
/// `Checkbox` widget with no `on_toggle`, so it never captures a press or
/// shows a pointer, and the row's button gets every click. Such a checkbox
/// always reports `Status::Disabled`; while the row is enabled it's drawn
/// as `Active` instead, so it reads exactly like [`checkbox_row`] at rest.
pub(crate) fn checkbox_indicator<'a, Message: 'a>(
    checked: bool,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use iced::widget::checkbox::Status;

    let style = theme.checkbox_style();
    Checkbox::new(checked)
        .size(CHECKBOX_SIZE)
        .icon(check_icon())
        .style(move |theme: &iced::Theme, status: Status| {
            let status = match status {
                Status::Disabled { is_checked } if !disabled => Status::Active { is_checked },
                status => status,
            };
            style(theme, status)
        })
        .into()
}

/// One option inside a [`radio_group`]/[`radio_group_horizontal`] — shared
/// so both layouts stay in sync. `message` is the already-resolved
/// `on_select(idx)` value: iced's `Radio::new` bakes its click message in
/// eagerly at construction (`FnOnce(V) -> Message`, called once per option
/// as the group is built), not lazily on click, so the caller's
/// `on_select` closure is invoked here rather than moved into iced's own
/// callback.
fn radio_option<'a, Message: Clone + 'a>(
    label: &'a str,
    idx: usize,
    selected: usize,
    message: Message,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.radio_style();
    let radio = Radio::new(label.to_string(), idx, Some(selected), move |_| message)
        .size(RADIO_SIZE)
        .spacing(theme.spacing().xs)
        .text_size(theme.typography().body)
        .font(theme.fonts().text)
        // The dot is drawn by `RadioDot` instead.
        .style(
            move |iced_theme: &iced::Theme, status| iced::widget::radio::Style {
                dot_color: Color::TRANSPARENT,
                ..style(iced_theme, status)
            },
        );
    Element::new(RadioDot {
        radio: radio.into(),
        selected: idx == selected,
        color: theme.colors().accent,
    })
}

/// The radio ring's diameter, enabled or disabled.
const RADIO_SIZE: f32 = 18.0;

/// How far the selected dot sits inside the ring, on every side.
/// iced's own radio dot is half the ring (9 px in 18), inset 4.5 px, and
/// its quads snap to the pixel grid: at scale 1 the inset rounds to 5 on
/// one side and 4 on the other, so the dot sat a pixel off center, up or
/// down with the row's position. A whole inset rounds the same on both
/// sides, so the dot is 8 px, centered.
const RADIO_DOT_INSET: f32 = 5.0;

/// The selected dot inside a radio `ring`: [`RADIO_DOT_INSET`] in from
/// every side.
fn radio_dot_bounds(ring: iced::Rectangle) -> iced::Rectangle {
    iced::Rectangle {
        x: ring.x + RADIO_DOT_INSET,
        y: ring.y + RADIO_DOT_INSET,
        width: ring.width - 2.0 * RADIO_DOT_INSET,
        height: ring.height - 2.0 * RADIO_DOT_INSET,
    }
}

/// An iced [`Radio`] whose dot it draws itself, at [`radio_dot_bounds`] of
/// the radio's ring (its first layout child), and otherwise the radio
/// untouched: same state, layout, events and cursor.
struct RadioDot<'a, Message> {
    radio: Element<'a, Message>,
    selected: bool,
    color: Color,
}

impl<Message> iced::advanced::Widget<Message, iced::Theme, iced::Renderer>
    for RadioDot<'_, Message>
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.radio.as_widget().tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.radio.as_widget().state()
    }

    fn children(&self) -> Vec<iced::advanced::widget::Tree> {
        self.radio.as_widget().children()
    }

    fn diff(&self, tree: &mut iced::advanced::widget::Tree) {
        self.radio.as_widget().diff(tree);
    }

    fn size(&self) -> iced::Size<Length> {
        self.radio.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        self.radio.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.radio
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        self.radio.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &iced::Renderer,
    ) -> iced::advanced::mouse::Interaction {
        self.radio
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::advanced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        self.radio
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
        let Some(ring) = layout.children().next() else {
            return;
        };
        if self.selected {
            let dot = radio_dot_bounds(ring.bounds());
            renderer.fill_quad(
                iced::advanced::renderer::Quad {
                    bounds: dot,
                    border: Border {
                        radius: (dot.width / 2.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                self.color,
            );
        }
    }
}

/// Vertical group of radio options. `selected` is the active index;
/// `on_select` receives the newly-picked index. 18px circles, `accent` dot
/// when selected — see `theme.radio_style()` for the color matrix. State
/// (which index is selected) is owned by the caller, same convention as
/// every other selection primitive in this module.
///
/// **Keyboard focus:** the whole group is one Tab stop, not one per option —
/// the macOS/ARIA "radio group" convention (see [`selection_group_focus`]'s
/// own doc, shared with [`segmented_control`]): ↑/↓/←/→ move (and
/// immediately publish) the selection, wrapping at both ends, and the ring
/// surrounds whichever option is currently selected.
pub fn radio_group<'a, Message: Clone + 'a>(
    options: &'a [&'a str],
    selected: usize,
    on_select: impl Fn(usize) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut col = column![].spacing(theme.spacing().sm);
    for (idx, label) in options.iter().enumerate() {
        col = col.push(radio_option(label, idx, selected, on_select(idx), theme));
    }
    selection_group_focus(col.into(), Some(selected), options.len(), on_select, theme)
}

/// [`radio_group`] laid out in a row instead of a column, for a small set
/// of options where a horizontal layout reads better. Same one-Tab-stop
/// keyboard behavior — see that function's doc.
pub fn radio_group_horizontal<'a, Message: Clone + 'a>(
    options: &'a [&'a str],
    selected: usize,
    on_select: impl Fn(usize) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut r = row![]
        .spacing(theme.spacing().md)
        .align_y(iced::Alignment::Center);
    for (idx, label) in options.iter().enumerate() {
        r = r.push(radio_option(label, idx, selected, on_select(idx), theme));
    }
    selection_group_focus(r.into(), Some(selected), options.len(), on_select, theme)
}

/// The 18px ring/dot glyph [`radio_option`] draws (an outer ring, and,
/// only while `is_selected`, the dot at [`RADIO_DOT_INSET`] inside it, the
/// same as [`RadioDot`]'s), built here from two plain [`container`](fn@container)s
/// instead of a custom `Quad`/`canvas` draw: this crate already uses the
/// identical "circle from a fixed-size, pill-radius container" technique
/// for [`super::super::components::
/// data_display::avatar`], and a `Stack` of two such containers is exactly
/// as precise as the widget's own two quads for a plain ring+dot, with none
/// of a `canvas::Program`'s extra ceremony.
///
/// This exists at all because of a gap in iced 0.14, documented on
/// `HyprnuxTheme::radio_style`: `radio::Status` has no `Disabled` variant,
/// and `Radio::new` bakes its `on_click: Message` in unconditionally (no
/// `on_click_maybe` the way `Checkbox`/`Toggler` offer) — so a disabled
/// radio option can't be built by handing the real widget `None`, the way
/// [`checkbox_disabled`]/[`crate::primitives::toggle_disabled`] do; it has
/// to be a non-interactive stand-in that never constructs a `Message` at
/// all. An unselected option keeps the enabled ring's `border_subtle`, as
/// `checkbox_style`'s disabled empty box does (at half strength it
/// vanishes in light mode); the selected ring and dot's `accent` are
/// dimmed to half, as the checked checkbox's fill is.
fn radio_glyph_disabled<'a, Message: 'a>(
    is_selected: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    const SIZE: f32 = RADIO_SIZE;
    const DOT_SIZE: f32 = SIZE - 2.0 * RADIO_DOT_INSET;

    let ring_color = if is_selected {
        Color {
            a: colors.accent.a * 0.5,
            ..colors.accent
        }
    } else {
        colors.border_subtle
    };

    let ring = container(Space::new())
        .width(Length::Fixed(SIZE))
        .height(Length::Fixed(SIZE))
        .style(move |_theme: &iced::Theme| container::Style {
            background: None,
            border: Border {
                color: ring_color,
                width: 1.5,
                radius: (SIZE / 2.0).into(),
            },
            ..Default::default()
        });

    if !is_selected {
        return ring.into();
    }

    let dot_color = Color {
        a: colors.accent.a * 0.5,
        ..colors.accent
    };
    let dot = container(Space::new())
        .width(Length::Fixed(DOT_SIZE))
        .height(Length::Fixed(DOT_SIZE))
        .style(move |_theme: &iced::Theme| container::Style {
            background: Some(dot_color.into()),
            border: Border {
                radius: (DOT_SIZE / 2.0).into(),
                ..Default::default()
            },
            ..Default::default()
        });

    Stack::new()
        .push(ring)
        .push(container(dot).padding(RADIO_DOT_INSET))
        .width(Length::Fixed(SIZE))
        .height(Length::Fixed(SIZE))
        .into()
}

/// The disabled counterpart of [`radio_option`] — same 18px glyph and label
/// typography/spacing, dimmed to `text_disabled` and built from
/// [`radio_glyph_disabled`] instead of a live [`Radio`] widget (see that
/// function's doc for why a real, message-carrying `Radio` can't be used
/// here at all).
fn radio_option_disabled<'a, Message: 'a>(
    label: &'a str,
    idx: usize,
    selected: usize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row![
        radio_glyph_disabled(idx == selected, theme),
        text(label)
            .font(theme.fonts().text)
            .size(theme.typography().body)
            .style(theme.text_style(theme.colors().text_disabled)),
    ]
    .spacing(theme.spacing().xs)
    .align_y(iced::Alignment::Center)
    .into()
}

/// A visually disabled [`radio_group`] (no `on_select`, every option
/// non-interactive) — the `radio_group` counterpart to
/// [`checkbox_disabled`]/[`crate::primitives::toggle_disabled`]'s
/// "drop the callback, dim everything" convention. See
/// [`radio_glyph_disabled`]'s doc for why this can't simply pass `None`
/// into the real `Radio` widget the way those two do into `Checkbox`/
/// `Toggler`.
pub fn radio_group_disabled<'a, Message: 'a>(
    options: &'a [&'a str],
    selected: usize,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut col = column![].spacing(theme.spacing().sm);
    for (idx, label) in options.iter().enumerate() {
        col = col.push(radio_option_disabled(label, idx, selected, theme));
    }
    col.into()
}

#[cfg(test)]
mod radio_dot_tests {
    use super::*;

    /// Where the pixel grid puts an edge at logical `x`, at `scale`: the
    /// quad shader's snap, `round(x * scale + 0.001)`.
    fn snapped(x: f32, scale: f32) -> f32 {
        (x * scale + 0.001).round()
    }

    /// The dot is centered in the ring. At scale 1 and 2 the gaps
    /// on either side of it are equal wherever the row puts the ring (a
    /// fractional position included); at a fractional scale they differ by
    /// at most one physical pixel, the most any snapped pair can.
    #[test]
    fn the_dot_is_centered_in_the_ring_on_the_pixel_grid() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0, 2.5] {
            for y in [0.0_f32, 0.25, 0.4, 0.5, 0.6, 0.75, 13.3] {
                let ring = iced::Rectangle {
                    x: y,
                    y,
                    width: RADIO_SIZE,
                    height: RADIO_SIZE,
                };
                let dot = radio_dot_bounds(ring);
                assert!(
                    ((dot.center_y() - ring.center_y()).abs()) < 1e-4,
                    "dot centered in logical px"
                );
                let before = snapped(dot.y, scale) - snapped(ring.y, scale);
                let after =
                    snapped(ring.y + ring.height, scale) - snapped(dot.y + dot.height, scale);
                let limit = if scale.fract() == 0.0 { 0.0 } else { 1.0 };
                assert!(
                    (before - after).abs() <= limit,
                    "scale {scale}, ring at {y}: gaps {before} and {after}"
                );
            }
        }
    }

    /// A dot half the ring's size (iced's own geometry) fails the same check
    /// at scale 1, which is why the dot is inset by `RADIO_DOT_INSET`.
    #[test]
    fn a_half_size_dot_was_off_center_at_scale_one() {
        let ring_y = 0.4_f32;
        let inset = RADIO_SIZE / 4.0;
        let before = snapped(ring_y + inset, 1.0) - snapped(ring_y, 1.0);
        let after = snapped(ring_y + RADIO_SIZE, 1.0) - snapped(ring_y + RADIO_SIZE - inset, 1.0);
        assert_ne!(before, after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard::key;

    #[test]
    fn segmented_control_disabled_builds() {
        let theme = HyprnuxTheme::new(false);
        let _: Element<'_, ()> = segmented_control_disabled(
            vec![
                (Some(IconName::Sun), "Auto", false),
                (None, "Day", true),
                (None, "Night", false),
            ],
            &theme,
        );
    }

    #[test]
    fn selection_arrow_delta_maps_right_and_down_to_next() {
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::ArrowRight)),
            Some(1)
        );
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::ArrowDown)),
            Some(1)
        );
    }

    #[test]
    fn selection_arrow_delta_maps_left_and_up_to_previous() {
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::ArrowLeft)),
            Some(-1)
        );
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::ArrowUp)),
            Some(-1)
        );
    }

    #[test]
    fn selection_arrow_delta_ignores_every_other_key() {
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::Enter)),
            None
        );
        assert_eq!(
            selection_arrow_delta(&key::Key::Named(key::Named::Escape)),
            None
        );
    }

    #[test]
    fn with_nothing_selected_the_first_arrow_picks_an_end() {
        assert_eq!(first_step(None, 1, 3), 0);
        assert_eq!(first_step(None, -1, 3), 2);
        assert_eq!(first_step(Some(1), 1, 3), 2);
    }

    #[test]
    fn selection_step_moves_by_one_within_bounds() {
        assert_eq!(selection_step(1, 1, 3), 2);
        assert_eq!(selection_step(1, -1, 3), 0);
    }

    #[test]
    fn selection_step_wraps_past_the_last_option_to_the_first() {
        assert_eq!(selection_step(2, 1, 3), 0);
    }

    #[test]
    fn selection_step_wraps_before_the_first_option_to_the_last() {
        assert_eq!(selection_step(0, -1, 3), 2);
    }

    #[test]
    fn selection_step_is_a_no_op_shape_for_a_single_option() {
        // len == 1: every delta maps back to the only index there is.
        assert_eq!(selection_step(0, 1, 1), 0);
        assert_eq!(selection_step(0, -1, 1), 0);
    }

    #[test]
    fn selection_step_defends_against_an_empty_group() {
        assert_eq!(selection_step(0, 1, 0), 0);
    }

    /// `radio_group_disabled` builds no `Radio` widget at all (see
    /// `radio_glyph_disabled`'s doc — the real widget can't be constructed
    /// without a message that would fire on click), so unlike
    /// [`radio_group`]/[`radio_group_horizontal`] its `Message` bound is
    /// just `'a`, not `Clone + 'a`. Compiles with a deliberately non-`Clone`
    /// `Message` type to prove that relaxed bound stays in place.
    #[test]
    fn radio_group_disabled_does_not_require_message_clone() {
        struct NotClone;

        let theme = HyprnuxTheme::new(true);
        let options: &[&str] = &["Community", "Pro", "Enterprise"];

        for selected in 0..options.len() {
            let element: Element<'_, NotClone> = radio_group_disabled(options, selected, &theme);
            drop(element);
        }
    }

    /// The label reads on the chip's fill at rest, hovered and pressed, in
    /// both modes and for a pale accent; the ×, a glyph, clears the 3:1
    /// floor for non-text.
    #[test]
    fn a_removable_chip_reads_on_its_fill() {
        use crate::contrast::contrast_ratio;
        for dark in [true, false] {
            for accent in [None, Some("#F5D90A"), Some("#E9F5FF")] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_accent(accent);
                let colors = theme.colors();
                let fill = AccentPillFill::of(&theme);
                for ground in [fill.rest, fill.hover, fill.pressed] {
                    assert_eq!(ground.a, 1.0, "opaque on any glass");
                    let label = contrast_ratio(colors.text_primary, ground);
                    assert!(label >= 4.5, "label {label} (dark {dark}, {accent:?})");
                    let cross = contrast_ratio(colors.text_secondary, ground);
                    assert!(cross >= 3.0, "× {cross} (dark {dark}, {accent:?})");
                }
            }
        }
    }

    /// The value and the prefix read on the trigger's pill, at rest and
    /// hovered, plain and active, in both modes and for a pale accent; a
    /// translucent fill is judged over the window's own tint.
    #[test]
    fn a_menu_trigger_reads_on_its_pill() {
        use crate::contrast::{composite, contrast_ratio};
        for dark in [true, false] {
            for accent in [None, Some("#F5D90A"), Some("#E9F5FF")] {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme.set_accent(accent);
                let colors = *theme.colors();
                for active in [false, true] {
                    let styles = MenuTriggerStyles::of(active, 8.0, &theme);
                    for style in [styles.rest, styles.hover] {
                        let Some(iced::Background::Color(fill)) = style.background else {
                            panic!("a filled pill");
                        };
                        let ground = composite(fill, theme.opaque_base());
                        for (ink, role) in [
                            (colors.text_primary, "value"),
                            (colors.text_secondary, "prefix"),
                        ] {
                            let ratio = contrast_ratio(ink, ground);
                            assert!(
                                ratio >= 4.5,
                                "{role} {ratio} (dark {dark}, active {active}, {accent:?})"
                            );
                        }
                    }
                }
            }
        }
    }

    /// A press, `Enter` or `Space` sends the flipped value; the disabled
    /// pill sends nothing and is no Tab stop.
    #[test]
    fn a_toggle_pill_flips_on_a_press_or_a_key() {
        use iced::widget::Id;
        let theme = HyprnuxTheme::new(true);
        let pill = iced::widget::container(toggle_pill(
            IconName::Star,
            "Picks",
            false,
            |on| on,
            Some("A tip"),
            &theme,
        ))
        .id(Id::new("pill"));
        let mut ui = iced_test::simulator(pill);
        ui.click(Id::new("pill")).expect("on screen");
        ui.tap_key(key::Named::Enter);
        ui.tap_key(key::Named::Space);
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), [true; 3]);

        let disabled: Element<'_, bool> =
            toggle_pill_disabled(IconName::Star, "Picks", true, None, &theme);
        let mut ui = iced_test::simulator(iced::widget::container(disabled).id(Id::new("off")));
        ui.click(Id::new("off")).expect("on screen");
        ui.tap_key(key::Named::Enter);
        assert_eq!(ui.into_messages().count(), 0);

        let stops = |mut element: Element<'_, bool>| {
            use iced::advanced::layout::{self, Layout};
            use iced::advanced::widget::Tree;
            let renderer = crate::internal::test_support::renderer();
            let mut tree = Tree::new(&element);
            let node = element.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(iced::Size::ZERO, iced::Size::new(400.0, 100.0)),
            );
            let mut stops = crate::internal::test_support::Stops(0);
            element
                .as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &renderer, &mut stops);
            stops.0
        };
        let enabled = toggle_pill(IconName::Star, "Picks", false, |on| on, None, &theme);
        assert_eq!(stops(enabled), 1);
        let disabled = toggle_pill_disabled(IconName::Star, "Picks", true, None, &theme);
        assert_eq!(stops(disabled), 0);
    }

    #[test]
    fn backspace_and_delete_remove_a_chip_with_enter_and_space() {
        use iced::widget::Id;
        let theme = HyprnuxTheme::new(true);
        let chip = removable_chip_focusable("Free", "free", &theme).id(Id::new("free"));
        let mut ui = iced_test::simulator(row![chip]);
        ui.click(Id::new("free")).expect("on screen");
        for named in [
            key::Named::Backspace,
            key::Named::Delete,
            key::Named::Enter,
            key::Named::Space,
            key::Named::ArrowRight,
        ] {
            ui.tap_key(named);
        }
        ui.tap_key(key::Key::Character("x".into()));
        // The click, then the four removing keys; the others send nothing.
        assert_eq!(ui.into_messages().collect::<Vec<_>>(), ["free"; 5]);
    }

    /// `labels` as named chips in one row, the add chip last.
    fn chip_row(labels: &[&'static str], theme: &HyprnuxTheme) -> Element<'static, &'static str> {
        use iced::widget::Id;
        let mut chips: Vec<Element<'static, &'static str>> = labels
            .iter()
            .map(|&label| {
                removable_chip_focusable(label, label, theme)
                    .id(Id::new(label))
                    .into()
            })
            .collect();
        chips.push(
            add_chip_focusable("Add", "add", theme)
                .id(Id::new("add"))
                .into(),
        );
        iced::widget::Row::with_children(chips).into()
    }

    /// The chip focused in a row of `before`, once the app shows `after`
    /// instead, is the one that took its place: what holds the focus then.
    fn focus_after(
        before: &[&'static str],
        focused: &'static str,
        after: &[&'static str],
    ) -> Option<iced::widget::Id> {
        use iced::advanced::layout::{self, Layout};
        use iced::advanced::widget::operation::{black_box, focusable, Outcome};
        use iced::advanced::widget::{Operation, Tree};
        let theme = HyprnuxTheme::new(true);
        let renderer = crate::internal::test_support::renderer();
        let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(800.0, 100.0));

        let mut shown = chip_row(before, &theme);
        let mut tree = Tree::new(&shown);
        let node = shown.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut focus = focusable::focus::<()>(iced::widget::Id::new(focused));
        shown
            .as_widget_mut()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut focus);

        let mut shown = chip_row(after, &theme);
        tree.diff(shown.as_widget());
        let node = shown.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut find = focusable::find_focused();
        shown.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &mut black_box(&mut find),
        );
        match find.finish() {
            Outcome::Some(id) => Some(id),
            _ => None,
        }
    }

    #[test]
    fn a_removed_chip_hands_the_focus_on() {
        use iced::widget::Id;
        assert_eq!(
            focus_after(&["a", "b", "c"], "b", &["a", "c"]),
            Some(Id::new("c")),
            "to the next chip"
        );
        assert_eq!(
            focus_after(&["a", "b", "c"], "c", &["a", "b"]),
            Some(Id::new("add")),
            "to the add chip after the last"
        );
    }
}
