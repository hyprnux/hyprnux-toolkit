//! Grouped-row list system — the settings-style row convention used by
//! Apple/GNOME "boxed lists". A general-purpose
//! primitive for any label/description/trailing-control row;
//! `hyprnux-settings` renders its manifest controls through it.

use iced::widget::{button as iced_button, column, container, row, text, Space};
use iced::{Border, Color, Element, Length, Padding, Shadow};

use crate::components::focus::focusable;
use crate::components::row_layout::row_line;
use crate::icons::{icon_text, IconName};
use crate::internal::text_fade::line_width;
use crate::primitives::selection::checkbox_indicator;
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

/// What a list row shows in its leading column: nothing, an icon,
/// or any element (an initials avatar, a photo, a color swatch).
///
/// Every `list_row*` function takes `impl Into<RowLeading>`, so the icon
/// calls read as they always have (`None`, `Some(IconName::Wifi)`, or a
/// bare `IconName::Wifi`) and an element goes through
/// [`RowLeading::element`]. Rows with an element leading belong in
/// [`grouped_list_leading`], so the dividers start under the title.
pub enum RowLeading<'a, Message> {
    /// No leading column.
    None,
    /// A Phosphor icon at `icon_medium`, `text_secondary` (`text_disabled`
    /// on a disabled row).
    Icon(IconName),
    /// Any element, centered in a column `width` px wide. A disabled row
    /// can't dim it (iced has no group opacity): pass an element that
    /// already reads as disabled.
    Element {
        element: Element<'a, Message>,
        width: f32,
    },
}

impl<'a, Message> RowLeading<'a, Message> {
    /// `element` in a leading column `width` px wide — for an avatar, the
    /// avatar's own size (`theme.sizing().control_height`, 32px, keeps the
    /// row at a titled row's height).
    pub fn element(element: impl Into<Element<'a, Message>>, width: f32) -> Self {
        RowLeading::Element {
            element: element.into(),
            width,
        }
    }
}

impl<'a, Message> From<Option<IconName>> for RowLeading<'a, Message> {
    fn from(icon: Option<IconName>) -> Self {
        icon.map_or(RowLeading::None, RowLeading::Icon)
    }
}

impl<'a, Message> From<IconName> for RowLeading<'a, Message> {
    fn from(icon: IconName) -> Self {
        RowLeading::Icon(icon)
    }
}

/// A list row's title: its text, and optionally an element set
/// on the title's line just before the text, `gap` px from it (a marker,
/// a status dot). The description keeps the title column's left edge,
/// under the element (as a marked settings row's does), and the element
/// centers on the title's line whether or not a description wraps below. It goes after the leading column, so a row can have both.
///
/// Every `list_row*` function takes `impl Into<RowTitle>`, so a plain
/// `&str` or `&String` title reads as it always has.
pub struct RowTitle<'a, Message> {
    text: String,
    prefix: Option<TitlePrefix<'a, Message>>,
}

struct TitlePrefix<'a, Message> {
    element: Element<'a, Message>,
    width: f32,
    gap: f32,
}

impl<'a, Message> RowTitle<'a, Message> {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            prefix: None,
        }
    }

    /// `element` before the title text, in a column `width` px wide and
    /// `gap` px from the text.
    pub fn prefix(
        mut self,
        element: impl Into<Element<'a, Message>>,
        width: f32,
        gap: f32,
    ) -> Self {
        self.prefix = Some(TitlePrefix {
            element: element.into(),
            width,
            gap,
        });
        self
    }
}

impl<'a, Message> From<&str> for RowTitle<'a, Message> {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl<'a, Message> From<&String> for RowTitle<'a, Message> {
    fn from(text: &String) -> Self {
        Self::new(text.as_str())
    }
}

impl<'a, Message> From<String> for RowTitle<'a, Message> {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

/// How a list row reads: normal, disabled (not actionable right
/// now, its description still readable since it often says why), or
/// muted (the thing it stands for is off: icon, title and description
/// all at `text_disabled`). `false`/`true` convert to `Normal`/`Disabled`,
/// so [`list_row_disabled`]/[`list_row_selected`] still take a plain bool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowTone {
    #[default]
    Normal,
    Disabled,
    Muted,
}

impl From<bool> for RowTone {
    fn from(disabled: bool) -> Self {
        if disabled {
            RowTone::Disabled
        } else {
            RowTone::Normal
        }
    }
}

/// Uppercase caption label above a group of rows (`grouped_list`'s section
/// heading). Not part of `grouped_list` itself so a caller can place one
/// header over several stacked groups if needed.
pub fn group_header<'a, Message: 'a>(label: &str, theme: &HyprnuxTheme) -> Element<'a, Message> {
    container(
        text(label.to_uppercase())
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_tertiary)),
    )
    .padding([0.0, theme.spacing().sm])
    .into()
}

/// The chevron [`group_header_disclosure`] draws for `expanded`.
fn disclosure_chevron(expanded: bool) -> IconName {
    if expanded {
        IconName::CaretDown
    } else {
        IconName::CaretRight
    }
}

/// Shared layout behind [`group_header_disclosure`] and
/// [`group_header_trailing`]: `leading` → uppercase caption `label`
/// (`text_tertiary`, matching [`group_header`] exactly) → a `Fill` space →
/// optional `trailing`, all vertically centered, with identical padding
/// (`spacing().sm` horizontal, `spacing().xxs` vertical) between the two
/// callers.
///
/// Equal-height guarantee: `leading` is never actually absent — the two
/// callers below always pass a same-size (`icon_small`) element, a real
/// chevron for [`group_header_disclosure`] or an invisible [`Space`] for
/// [`group_header_trailing`] (see [`leading_spacer`]) — so this row's
/// natural height is always `max(icon_small, the caption line)`, identical
/// between both variants regardless of which one is on screen. That avoids
/// having to know or guess the caption text's exact rendered line height
/// (font metrics aren't a token this crate exposes) to keep the two headers
/// pixel-aligned.
fn header_row<'a, Message: 'a>(
    leading: Element<'a, Message>,
    label: &str,
    trailing: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let mut content = row![leading]
        .spacing(theme.spacing().xs)
        .align_y(iced::Alignment::Center);

    content = content.push(
        text(label.to_uppercase())
            .font(theme.fonts().small)
            .size(theme.typography().caption)
            .style(theme.text_style(theme.colors().text_tertiary)),
    );

    content = content.push(Space::new().width(Length::Fill));

    if let Some(trailing) = trailing {
        content = content.push(trailing);
    }

    container(content)
        .padding([theme.spacing().xxs, theme.spacing().sm])
        .width(Length::Fill)
        .into()
}

/// An invisible `icon_small`-by-`icon_small` placeholder for
/// [`header_row`]'s `leading` slot — what [`group_header_trailing`] passes
/// so its row lays out to the exact same height as
/// [`group_header_disclosure`]'s chevron row without rendering anything.
/// See [`header_row`]'s own doc for why this is the equal-height mechanism.
fn leading_spacer<'a, Message: 'a>(theme: &HyprnuxTheme) -> Element<'a, Message> {
    let size = theme.sizing().icon_small;
    Space::new().width(size).height(size).into()
}

/// A clickable header for a collapsible group of rows: the caller owns
/// `expanded` and renders or omits the group's own body — this component
/// holds no state of its own, the same "caller owns the expanded state"
/// convention [`crate::components::disclosure::disclosure`] uses for
/// content sections. Text treatment matches [`group_header`] exactly
/// (uppercase caption, `text_tertiary`), with a leading chevron
/// (`CaretRight` collapsed / `CaretDown` expanded, see
/// [`disclosure_chevron`]) that is the *only* signal of the current state —
/// not announced to screen readers (iced 0.14 has no accessibility tree),
/// so this is a purely visual affordance. `trailing`, if given, is
/// right-aligned (a status line, a count) and sits inside the click target:
/// keep it non-interactive, since a button inside it would sit inside
/// this header's own button.
///
/// Keyboard-focusable via [`crate::components::focus::focusable`]: Tab/
/// Shift+Tab traversal, a drawn `border_focus` ring, and `Enter`/`Space`
/// publishing `on_toggle` — at the same rounded radius
/// (`theme.radii_for(SurfaceLevel::Regular)`) the hover/press fill uses
/// (`primitives::button`'s own `button_ring_radius` picks the same token),
/// so the whole header reads as a soft pill rather than a hard-edged strip.
pub fn group_header_disclosure<'a, Message: Clone + 'a>(
    label: &str,
    expanded: bool,
    on_toggle: Message,
    trailing: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let chevron = icon_text(disclosure_chevron(expanded), theme.sizing().icon_small)
        .style(theme.text_style(theme.colors().text_tertiary));

    let content = header_row(chevron.into(), label, trailing, theme);
    let hover_overlay = theme.colors().hover_overlay;
    let pressed_overlay = theme.colors().pressed_overlay;
    let text_primary = theme.colors().text_primary;
    let radius = theme.radii_for(SurfaceLevel::Regular);
    let activate = on_toggle.clone();

    let button = iced_button(content)
        .padding(0)
        .width(Length::Fill)
        .style(move |_theme: &iced::Theme, status: iced_button::Status| {
            let background = match status {
                iced_button::Status::Active | iced_button::Status::Disabled => None,
                iced_button::Status::Hovered => Some(hover_overlay.into()),
                iced_button::Status::Pressed => Some(pressed_overlay.into()),
            };
            iced_button::Style {
                background,
                text_color: text_primary,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: radius.into(),
                },
                shadow: Shadow::default(),
                snap: false,
            }
        })
        .on_press(on_toggle);

    focusable(button, Some(activate), radius, theme)
}

/// A static counterpart to [`group_header_disclosure`]: the same header
/// text treatment, no chevron, not a button — nothing to click, nothing to
/// toggle. For a header shown while its group is filtered (e.g. a search
/// field is active), in place of the interactive disclosure header the
/// unfiltered view shows: `group_header_trailing("Search results",
/// Some(text("3 results")))`.
///
/// Row height and horizontal/vertical padding are identical to
/// [`group_header_disclosure`]'s (see [`header_row`]'s own doc for the
/// equal-height mechanism), so a page toggling between the two states never
/// jumps vertically.
pub fn group_header_trailing<'a, Message: 'a>(
    label: &str,
    trailing: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    header_row(leading_spacer(theme), label, trailing, theme)
}

/// Shared row content: leading icon (optional) → title + description
/// (stacked) → trailing content (right-aligned). Padding is uniform
/// `spacing().sm` (12px); for a single-line row (no description) this
/// naturally works out to the 44px minimum row height of a settings row
/// (`icon_medium` 20px + 12px top/bottom padding) without hardcoding a
/// literal height — a row with a description simply grows taller.
/// `tone` sets the ink ([`RowTone`]): `Disabled` dims the leading icon and
/// title to `text_disabled` and keeps the description at `text_tertiary`
/// (it often says why); `Muted` dims the description too.
/// A row's inside: icon, title/description, trailing, padded `sm` all
/// round. `selected` fills a rounded highlight inset `xxs` from the row's
/// edges with [`HyprnuxTheme::selection_fill`] — the highlight's
/// radius is the group's own minus that inset, so it sits concentric
/// inside `grouped_list`'s rounded corners instead of poking past them on
/// the first/last row. The inset comes out of the padding, so a selected
/// row has exactly an unselected one's size and widget tree.
fn row_content<'a, Message: 'a>(
    leading: RowLeading<'a, Message>,
    title: RowTitle<'a, Message>,
    description: Option<&str>,
    trailing: Option<Element<'a, Message>>,
    tone: RowTone,
    selected: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let colors = theme.colors();
    let (icon_color, title_color, description_color) = match tone {
        RowTone::Normal => (
            colors.text_secondary,
            colors.text_primary,
            colors.text_tertiary,
        ),
        RowTone::Disabled => (
            colors.text_disabled,
            colors.text_disabled,
            colors.text_tertiary,
        ),
        RowTone::Muted => (
            colors.text_disabled,
            colors.text_disabled,
            colors.text_disabled,
        ),
    };

    let leading: Option<Element<'a, Message>> = match leading {
        RowLeading::None => None,
        RowLeading::Icon(icon_name) => Some(
            icon_text(icon_name, theme.sizing().icon_medium)
                .style(theme.text_style(icon_color))
                .into(),
        ),
        RowLeading::Element { element, width } => Some(container(element).center_x(width).into()),
    };

    // The trailing gets only the width the title leaves, so a long
    // summary never lays the title out narrower than it is.
    // Rounded up, or sub-pixel rounding can wrap the title to two lines.
    // The setting roles' font and size (the label dominates, the
    // description is quieter); the inks stay the row's `tone`'s.
    let label_role = theme.setting_label(false);
    let description_role = theme.setting_description(false);
    let text_width = line_width(&title.text, label_role.font, label_role.size).ceil();
    let title_text = text(title.text)
        .font(label_role.font)
        .size(label_role.size)
        .style(theme.text_style(title_color));
    let (title_line, title_width): (Element<'a, Message>, f32) = match title.prefix {
        None => (title_text.into(), text_width),
        Some(prefix) => (
            row![container(prefix.element).width(prefix.width), title_text]
                .spacing(prefix.gap)
                .align_y(iced::Alignment::Center)
                .into(),
            prefix.width + prefix.gap + text_width,
        ),
    };
    let mut label_col = column![title_line];
    if let Some(desc) = description {
        label_col = label_col.push(
            text(desc.to_string())
                .font(description_role.font)
                .size(description_role.size)
                .style(theme.text_style(description_color)),
        );
    }
    let content = row_line(
        leading,
        label_col
            .spacing(theme.spacing().xxs)
            .width(Length::Fill)
            .into(),
        trailing,
        title_width,
        theme.spacing().sm,
    );

    let inset = theme.spacing().xxs;
    let fill = selected.then(|| theme.selection_fill());
    let radius = (theme.radii_for(SurfaceLevel::Regular) - inset).max(0.0);
    let highlight = container(content)
        .padding(theme.spacing().sm - inset)
        .width(Length::Fill)
        .style(move |_theme: &iced::Theme| container::Style {
            background: fill.map(Into::into),
            border: Border {
                radius: radius.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });
    container(highlight)
        .padding(inset)
        .width(Length::Fill)
        .into()
}

/// One static row inside a `grouped_list`: leading icon, title + optional
/// description, trailing content. No hover/pressed feedback — for a row
/// whose trailing control is itself the interactive element (a toggle,
/// picker, slider) or whose value is display-only. Use `list_row_pressable`
/// when the whole row itself should be a click target.
pub fn list_row<'a, Message: 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    row_content(
        leading.into(),
        title.into(),
        description,
        Some(trailing.into()),
        RowTone::Normal,
        false,
        theme,
    )
}

/// [`list_row`] with an explicit `disabled` flag — dims the leading icon
/// and title to `text_disabled`, for a row that is temporarily
/// non-actionable: a "Connecting…" status row mid-operation (pair with
/// [`primitives::spinner_animated`](crate::primitives::spinner_animated) in
/// `trailing`), or an item the current state doesn't allow toggling. A
/// sibling function (`list_row`/`list_row_disabled`) rather than a bool
/// bolted onto `list_row` itself, so the common case keeps its exact
/// original call shape — the same convention `button`/`button_disabled`
/// and `text_field`/`text_field_disabled` already use.
pub fn list_row_disabled<'a, Message: 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    tone: impl Into<RowTone>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    list_row_selected(leading, title, description, trailing, tone, false, theme)
}

/// [`list_row_disabled`] that can show as **selected**: a static
/// row marked as the one whose sheet or sub-page is open, with the same
/// inset fill [`list_row_pressable_selected`] draws. For a row that isn't
/// a click target of its own (its trailing control is), so it needn't
/// become pressable just to show it's the open one. `list_row`,
/// `list_row_disabled` and this build the same widget tree whatever
/// `disabled` and `selected` are, so marking a row selected leaves every
/// focus ring and hover on the page as it was. A disabled or muted row
/// ([`RowTone`]; a bool still works) can show selected too: dimmed ink on
/// the fill.
pub fn list_row_selected<'a, Message: 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    tone: impl Into<RowTone>,
    selected: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    list_row_with(
        leading,
        title,
        description,
        trailing,
        RowOptions {
            tone: tone.into(),
            selected,
            ..RowOptions::default()
        },
        theme,
    )
}

/// How a static row draws — [`list_row_with`]'s options. Build it with
/// `..RowOptions::default()` so a new option never breaks a call site; the
/// default is [`list_row`]'s plain row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowOptions {
    /// The ink ([`list_row_disabled`]).
    pub tone: RowTone,
    /// The selected fill ([`list_row_selected`]).
    pub selected: bool,
    /// Among a section's own rows, outside a [`grouped_list`]: laid out
    /// like [`list_row_pressable_flush`], so a static row (a page that
    /// can't open right now, say) lines up with the flush pressable rows
    /// and the fields around it.
    pub flush: bool,
}

/// Every static row's general form: [`list_row`] drawn as `options` says —
/// see [`RowOptions`]. No hover or press, whatever the options.
pub fn list_row_with<'a, Message: 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    options: RowOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let row = row_content(
        leading.into(),
        title.into(),
        description,
        Some(trailing.into()),
        options.tone,
        options.selected,
        theme,
    );
    if options.flush {
        bleed_into_section(row, theme)
    } else {
        row
    }
}

/// A flush row's layout ([`list_row_pressable_flush`]): the row laid out
/// `spacing().sm` wider than the room it takes on each side, so its content
/// (inset by that much) sits on the section's content edges and its fill
/// spreads into the section's padding.
fn bleed_into_section<'a, Message: 'a>(
    row: Element<'a, Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let bleed = theme.spacing().sm;
    // Negative side padding lays the row out `2 × bleed` wider than the
    // room it takes and moves it `bleed` left.
    container(row)
        .width(Length::Fill)
        .padding(Padding {
            left: -bleed,
            right: -bleed,
            ..Padding::ZERO
        })
        .into()
}

/// A `list_row` whose whole row is a click target: shows a subtle
/// `hover_overlay`-tier fill on hover and a slightly darker `pressed_overlay`
/// tone on click — the same interactive-state language as buttons/inputs,
/// so settings rows give the same feedback as every other control.
///
/// Keyboard-focusable via `components::focus::focusable`: Tab/Shift+Tab
/// traversal, a drawn `border_focus` ring, and `Enter`/`Space` activating
/// `on_press` — the wrapping call at the end of this function.
///
/// `on_press: None` disables the row: the button gets no handler at all
/// (iced's own `Status::Disabled`, the `button`/`button_disabled`
/// convention), no hover/press overlay ever shows, and `row_content`'s
/// `disabled` dimming applies to its icon/title — a "Connecting…" row
/// mid-operation that's still a real `list_row_pressable` (e.g. tapping it
/// again while connecting should do nothing) uses this instead of
/// `list_row_disabled`.
pub fn list_row_pressable<'a, Message: Clone + 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    list_row_pressable_selected(
        leading,
        title,
        description,
        trailing,
        on_press,
        false,
        theme,
    )
}

/// [`list_row_pressable`] that can show as **selected**: the row
/// whose sub-page is open beside it in a master-detail layout. `selected`
/// draws the sidebar's own selected-item fill ([`HyprnuxTheme::
/// selection_fill`]) as a rounded highlight inset inside the row (see
/// `row_content`'s doc), and suppresses the hover/press overlay while it's
/// on, like a selected nav item. Toggling `selected` changes neither the
/// row's size nor its widget tree, so focus and hover state survive it.
pub fn list_row_pressable_selected<'a, Message: Clone + 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
    selected: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    list_row_pressable_with(
        leading,
        title,
        description,
        trailing,
        on_press,
        PressableRowOptions {
            selected,
            ..PressableRowOptions::default()
        },
        theme,
    )
}

/// How a pressable row draws — [`list_row_pressable_with`]'s
/// options. Build it with `..PressableRowOptions::default()` so a new
/// option never breaks a call site; the default is
/// [`list_row_pressable`]'s plain row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PressableRowOptions {
    /// The selected fill ([`list_row_pressable_selected`]).
    pub selected: bool,
    /// Draw the hover fill as if the pointer were on the row. For
    /// screenshots, where there is no pointer (a QA flag's job, never a
    /// shipped state); ignored on a selected or disabled row.
    pub highlighted: bool,
    /// Among a section's own rows, outside a [`grouped_list`]
    /// ([`list_row_pressable_flush`]'s layout).
    pub flush: bool,
    /// With `flush`: round the hover fill (and the focus ring) concentric
    /// with the section card's corners, instead of the square fill a row
    /// inside a `grouped_list` needs.
    pub rounded: bool,
}

/// Every pressable row's general form: [`list_row_pressable`] drawn as
/// `options` says — see [`PressableRowOptions`].
pub fn list_row_pressable_with<'a, Message: Clone + 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
    options: PressableRowOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let row = pressable_row(
        leading.into(),
        title.into(),
        description,
        Some(trailing.into()),
        on_press,
        options,
        theme,
    );
    if options.flush {
        bleed_into_section(row, theme)
    } else {
        row
    }
}

/// [`list_row_pressable`] for a row set among a section's own rows rather
/// than in a [`grouped_list`] (a « Login screen › » link under a page's
/// fields): its title and trailing sit on the section's content edges,
/// where the labels and fields of the rows around it do, and its hover and
/// press fill spreads past them into the section's padding by the row's own
/// inset (`spacing().sm`). The row takes the same width as its siblings;
/// only its fill and hit area are wider. It needs a parent with at least
/// that much side padding ([`section`](crate::components::section) has
/// `spacing().md`), or the fill reaches past the card's edge.
pub fn list_row_pressable_flush<'a, Message: Clone + 'a>(
    leading: impl Into<RowLeading<'a, Message>>,
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    trailing: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    list_row_pressable_with(
        leading,
        title,
        description,
        trailing,
        on_press,
        PressableRowOptions {
            flush: true,
            ..PressableRowOptions::default()
        },
        theme,
    )
}

/// A row of a checklist: a checkbox in the leading column, a title,
/// an optional description, and `trailing` free for a status (a ⚠
/// [`badge`](crate::components::badge), a count). The whole row is the
/// click target, as a [`list_row_pressable`]: a click, `Enter` or `Space`
/// anywhere on it publishes `on_toggle`, which carries the flipped value
/// (`Some(Message::GroupToggled(id, !checked))`). The checkbox is drawn
/// only, not a control of its own, so the row stays one Tab stop.
///
/// `on_toggle: None` disables the row: its title and checkbox dim and
/// nothing reacts. Say why in `description` ("Your own account stays an
/// administrator"), so a disabled row never leaves the reader guessing.
///
/// The checkbox sits in an `icon_medium` column, so these rows go in a
/// plain [`grouped_list`] (the dividers start under the title), under a
/// [`group_header`] for each group of choices.
pub fn checklist_row<'a, Message: Clone + 'a>(
    title: impl Into<RowTitle<'a, Message>>,
    description: Option<&str>,
    checked: bool,
    on_toggle: Option<Message>,
    trailing: Option<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let indicator = checkbox_indicator(checked, on_toggle.is_none(), theme);
    pressable_row(
        RowLeading::element(indicator, theme.sizing().icon_medium),
        title.into(),
        description,
        trailing,
        on_toggle,
        PressableRowOptions::default(),
        theme,
    )
}

/// [`list_row_pressable_selected`]'s body, with the trailing slot
/// optional for [`checklist_row`].
fn pressable_row<'a, Message: Clone + 'a>(
    leading: RowLeading<'a, Message>,
    title: RowTitle<'a, Message>,
    description: Option<&str>,
    trailing: Option<Element<'a, Message>>,
    on_press: Option<Message>,
    options: PressableRowOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let selected = options.selected;
    let highlighted = options.highlighted;
    // A flush rounded row's fill edge sits `md - sm` inside the section
    // card's edge: that much less than the card's radius keeps the two
    // corners concentric.
    let radius = if options.flush && options.rounded {
        (theme.radii_for(SurfaceLevel::Regular) - (theme.spacing().md - theme.spacing().sm))
            .max(0.0)
    } else {
        0.0
    };
    let content = row_content(
        leading,
        title,
        description,
        trailing,
        RowTone::from(on_press.is_none()),
        selected,
        theme,
    );
    let hover_overlay = theme.colors().hover_overlay;
    let pressed_overlay = theme.colors().pressed_overlay;
    let text_primary = theme.colors().text_primary;
    let activate = on_press.clone();

    let button = iced_button(content)
        .padding(0)
        .width(Length::Fill)
        .style(move |_theme: &iced::Theme, status: iced_button::Status| {
            let background = match status {
                _ if selected => None,
                iced_button::Status::Active if highlighted => Some(hover_overlay.into()),
                iced_button::Status::Active | iced_button::Status::Disabled => None,
                iced_button::Status::Hovered => Some(hover_overlay.into()),
                iced_button::Status::Pressed => Some(pressed_overlay.into()),
            };
            iced_button::Style {
                background,
                text_color: text_primary,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: radius.into(),
                },
                shadow: Shadow::default(),
                snap: false,
            }
        })
        .on_press_maybe(on_press);

    // Radius 0.0 by default: a row inside `grouped_list` is flush/
    // rectangular — only the group's own container has rounded corners
    // (see that fn's doc).
    focusable(button, activate, radius, theme)
}

/// One `Regular`/`Flat` container holding a stack of `list_row`/
/// `list_row_pressable` rows, separated by a 1px `border_subtle` divider
/// between rows (never around each row — that produces the "double-
/// bordered boxes" look of Regular-in-Regular nesting). The
/// divider is inset to start after the leading-icon column (icon width +
/// two row gaps) rather than spanning edge-to-edge, so it lines up with the
/// row's title text instead of running under the icon.
pub fn grouped_list<'a, Message: 'a>(
    rows: Vec<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    grouped_list_leading(rows, theme.sizing().icon_medium, theme)
}

/// [`grouped_list`] for rows whose leading column is `leading_width` px
/// wide ([`RowLeading::element`]'s `width`): the dividers start
/// under the title, as they do after an icon.
pub fn grouped_list_leading<'a, Message: 'a>(
    rows: Vec<Element<'a, Message>>,
    leading_width: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.surface_style(SurfaceLevel::Regular, Elevation::Flat);
    let divider_inset = leading_width + theme.spacing().sm * 2.0;
    let divider_color = theme.colors().border_subtle;

    let mut col = column![];
    let last = rows.len().saturating_sub(1);
    for (i, row_element) in rows.into_iter().enumerate() {
        col = col.push(row_element);
        if i != last {
            col = col.push(row![
                Space::new().width(divider_inset),
                iced::widget::rule::horizontal(1).style(move |_theme: &iced::Theme| {
                    iced::widget::rule::Style {
                        color: divider_color,
                        radius: 0.0.into(),
                        fill_mode: iced::widget::rule::FillMode::Full,
                        snap: true,
                    }
                }),
            ]);
        }
    }

    container(col).width(Length::Fill).style(style).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disclosure_chevron_points_right_when_collapsed_and_down_when_expanded() {
        assert_eq!(disclosure_chevron(false), IconName::CaretRight);
        assert_eq!(disclosure_chevron(true), IconName::CaretDown);
    }
}
