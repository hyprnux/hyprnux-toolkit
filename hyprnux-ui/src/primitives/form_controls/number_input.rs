//! Number inputs in their three styles, with locale-aware formatting.

use iced::advanced::text::Alignment as TextAlignment;
use iced::widget::{button as iced_button, column, container, row, rule, text};
use iced::{border, Color, Element, Length, Theme};

use crate::components::focus::focusable;
use crate::icons::{icon_text, IconName};
use crate::theme::{Elevation, HyprnuxTheme, SurfaceLevel};

/// Locale-aware number formatting for [`number_input`]. `Default` matches
/// today's plain formatting exactly (`.` decimal point, no digit grouping),
/// so `number_input` (which delegates to [`number_input_with_format`])
/// keeps its English output with zero call-site changes.
///
/// For a locale `number_input` can't express through separators alone
/// (e.g. a non-Latin numbering system), a caller formats the value itself
/// and skips `number_input`/`number_input_with_format` for a bespoke
/// readout built from [`slider`](fn@super::slider)-style primitives instead — this struct
/// intentionally stays a plain data holder, not a `Fn(f64) -> String`
/// trait object, so it stays `Clone`/`PartialEq`/storable in app state like
/// every other value in this crate.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberFormat {
    /// Character separating the integer and fractional parts (e.g. `.` for
    /// en-US, `,` for fr-FR).
    pub decimal_separator: char,
    /// Character inserted every 3 digits of the integer part (e.g. `\u{202f}`
    /// narrow no-break space for fr-FR's "1 234"). `None` — the
    /// default — means no grouping, matching today's behavior.
    pub group_separator: Option<char>,
}

impl NumberFormat {
    pub fn new(decimal_separator: char, group_separator: Option<char>) -> Self {
        Self {
            decimal_separator,
            group_separator,
        }
    }

    /// Format `value`, showing decimals only when `step` has decimals
    /// (same rule as the plain `format_number`), then applying this format's
    /// separators.
    pub fn format(&self, value: f64, step: f64) -> String {
        let plain = format_number(value, step);
        let (int_part, frac_part) = match plain.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (plain.as_str(), None),
        };
        let (sign, digits) = match int_part.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", int_part),
        };

        let mut out = String::with_capacity(plain.len() + 2);
        out.push_str(sign);
        match self.group_separator {
            Some(sep) => out.push_str(&group_digits(digits, sep)),
            None => out.push_str(digits),
        }
        if let Some(frac) = frac_part {
            out.push(self.decimal_separator);
            out.push_str(frac);
        }
        out
    }

    /// The value `text` spells in this format, or `None` — the inverse of
    /// [`Self::format`]: the decimal separator or a `.` mark the decimals,
    /// the group separator and spaces are ignored, and a `−` (U+2212)
    /// reads as `-`. A result that is not finite is `None`.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let mut plain = String::with_capacity(text.len());
        for c in text.trim().chars() {
            let c = if c == self.decimal_separator {
                '.'
            } else if c == '\u{2212}' {
                '-'
            } else if Some(c) == self.group_separator || c.is_whitespace() {
                continue;
            } else {
                c
            };
            plain.push(c);
        }
        plain.parse::<f64>().ok().filter(|value| value.is_finite())
    }
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self::new('.', None)
    }
}

/// Inserts `sep` every 3 digits from the right, e.g. `group_digits("1234", ' ')`
/// -> `"1 234"`.
fn group_digits(digits: &str, sep: char) -> String {
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        let from_end = bytes.len() - i;
        if i > 0 && from_end.is_multiple_of(3) {
            out.push(sep);
        }
        out.push(*b as char);
    }
    out
}

/// Number input with minus/plus stepper buttons, in today's English/plain
/// formatting — equivalent to `number_input_with_format(value, min, max,
/// step, suffix.map(str::to_string), &NumberFormat::default(), on_change,
/// theme)`. Kept as its own function so every existing call site keeps
/// compiling unchanged; see [`number_input_with_format`] for the
/// locale-aware, owned-suffix form.
pub fn number_input<'a, Message: Clone + 'a>(
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    suffix: Option<&str>,
    on_change: impl Fn(f64) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    number_input_with_format(
        value,
        min,
        max,
        step,
        suffix.map(str::to_string),
        &NumberFormat::default(),
        on_change,
        theme,
    )
}

/// Number input with minus/plus stepper buttons, at [`NumberInputStyle::default`]
/// — equivalent to `number_input_styled(.., NumberInputStyle::default(),
/// theme)`. Kept as its own function (rather than growing a style parameter)
/// so every existing call site keeps compiling unchanged; see
/// [`number_input_styled`] for the style-selectable form.
///
/// `suffix` is owned (rather than borrowed, like [`number_input`]'s) so a
/// caller can pass a translated unit string built at render time (e.g. a
/// pluralized "élément(s)") without fighting the borrow checker over its
/// lifetime. `format` controls the decimal/grouping separators the numeric
/// part renders with — see [`NumberFormat`].
#[allow(clippy::too_many_arguments)]
pub fn number_input_with_format<'a, Message: Clone + 'a>(
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    suffix: Option<String>,
    format: &NumberFormat,
    on_change: impl Fn(f64) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    number_input_styled(
        value,
        min,
        max,
        step,
        suffix,
        format,
        on_change,
        NumberInputStyle::default(),
        theme,
    )
}

/// Visual style for [`number_input_styled`] — the `--number-style 1|2|3` A/B
/// in the showcase's Form Controls page.
///
/// Every style follows the single-frame rule `password_field` uses (see
/// `primitives::input`'s doc on that function): exactly one frame — built
/// from `HyprnuxTheme::surface_style`, same as `search_field`'s single
/// frame — carries the visible background/border for a given field or
/// capsule, never a bordered box nested inside another bordered box, and
/// the stepper buttons inside it are ghost (`stepper_button`'s own style:
/// transparent idle, `hover_overlay`/`pressed_overlay` on interaction, zero
/// border), with their outer corners cut to match the frame's own radius
/// exactly on the edge they sit flush against — so a hover highlight never
/// shows a square corner poking out of a rounded frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberInputStyle {
    /// `[ − | value suffix | + ]` in one field frame, with hairline
    /// vertical dividers between the value and each ghost stepper button.
    #[default]
    Inline,
    /// A single-frame value field (value right-aligned + suffix) and, a few
    /// px to its right, a separate small up/down stepper control — macOS's
    /// `NSStepper` beside its text field.
    MacOs,
    /// The value as plain text, then one capsule "− | +" segmented
    /// stepper, divider in the middle — iOS's `UIStepper`.
    Ios,
}

/// [`number_input_with_format`] at an explicit [`NumberInputStyle`] — see
/// that enum's doc for the three looks and the bug this replaced. Resolves
/// the display string and the min/max-clamped `on_change` messages once,
/// then hands them to the style-specific layout function; `on_dec`/`on_inc`
/// are `None` exactly at `min`/`max`, which every style dims its
/// corresponding stepper control for (`stepper_button`'s own
/// `Status::Disabled` styling, via `on_press_maybe`).
#[allow(clippy::too_many_arguments)]
pub fn number_input_styled<'a, Message: Clone + 'a>(
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    suffix: Option<String>,
    format: &NumberFormat,
    on_change: impl Fn(f64) -> Message + 'a,
    style: NumberInputStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let display = number_display(value, step, suffix, format);

    let new_dec = (value - step).max(min);
    let new_inc = (value + step).min(max);
    let on_dec = (value > min).then(|| on_change(new_dec));
    let on_inc = (value < max).then(|| on_change(new_inc));

    number_input_layout(&display, on_dec, on_inc, style, false, theme)
}

/// A visually disabled [`number_input_with_format`], at
/// [`NumberInputStyle::default`] — equivalent to
/// `number_input_disabled_styled(.., NumberInputStyle::default(), theme)`.
/// Takes no `min`/`max`/`on_change`: the value is shown, nothing can change
/// it. `Message` still needs `Clone` only because the stepper buttons are the
/// same `Message`-generic widgets the live control builds.
pub fn number_input_disabled<'a, Message: Clone + 'a>(
    value: f64,
    step: f64,
    suffix: Option<String>,
    format: &NumberFormat,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    number_input_disabled_styled(
        value,
        step,
        suffix,
        format,
        NumberInputStyle::default(),
        theme,
    )
}

/// [`number_input_disabled`] at an explicit [`NumberInputStyle`] — the
/// disabled counterpart of [`number_input_styled`]: same display string
/// (`format.format(value, step)` + `suffix`), both steppers `on_press: None`
/// (so dim and not Tab stops), the value in `text_disabled` and each style's
/// background frame at fill alpha x0.6 with its border unchanged —
/// `HyprnuxTheme::input_style`'s own `Status::Disabled` rule.
pub fn number_input_disabled_styled<'a, Message: Clone + 'a>(
    value: f64,
    step: f64,
    suffix: Option<String>,
    format: &NumberFormat,
    style: NumberInputStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let display = number_display(value, step, suffix, format);
    number_input_layout(&display, None, None, style, true, theme)
}

/// The text a number input shows: the formatted value followed by `suffix`.
fn number_display(value: f64, step: f64, suffix: Option<String>, format: &NumberFormat) -> String {
    match suffix {
        Some(s) => format!("{}{}", format.format(value, step), s),
        None => format.format(value, step),
    }
}

/// Dispatches to the per-style layout function.
fn number_input_layout<'a, Message: Clone + 'a>(
    display: &str,
    on_dec: Option<Message>,
    on_inc: Option<Message>,
    style: NumberInputStyle,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    match style {
        NumberInputStyle::Inline => number_input_inline(display, on_dec, on_inc, disabled, theme),
        NumberInputStyle::MacOs => number_input_macos(display, on_dec, on_inc, disabled, theme),
        NumberInputStyle::Ios => number_input_ios(display, on_dec, on_inc, disabled, theme),
    }
}

/// The background frame every [`NumberInputStyle`] draws (field, stepper
/// cell or capsule): `SurfaceLevel::Thick`, flat, at `radius`. `disabled`
/// scales only the fill alpha by `0.6` (the border stays), mirroring
/// `HyprnuxTheme::input_style`'s `Status::Disabled`; enabled is exactly
/// `theme.surface_style(Thick, Flat)`'s output at that radius.
fn number_frame_style(
    theme: &HyprnuxTheme,
    radius: f32,
    disabled: bool,
) -> impl Fn(&Theme) -> container::Style {
    let alpha = theme.resolve_tier_alpha(SurfaceLevel::Thick);
    crate::internal::materials::surface_style(
        SurfaceLevel::Thick,
        Elevation::Flat,
        theme.is_dark(),
        theme.surface_tint_for(SurfaceLevel::Thick),
        if disabled { alpha * 0.6 } else { alpha },
        radius,
    )
}

/// The ink of a number input's value text.
fn number_value_ink(theme: &HyprnuxTheme, disabled: bool) -> Color {
    if disabled {
        theme.colors().text_disabled
    } else {
        theme.colors().text_primary
    }
}

/// The focus-ring radius for a [`stepper_button`]: the ring is drawn with
/// one uniform radius, and each call site rounds only one side of its
/// `corner` (`border::left`/`right`/`top`/`bottom`), so the largest corner
/// is that side's radius.
fn max_corner_radius(corner: iced::border::Radius) -> f32 {
    corner
        .top_left
        .max(corner.top_right)
        .max(corner.bottom_right)
        .max(corner.bottom_left)
}

/// A ghost icon button for a number-input stepper: transparent idle fill,
/// `hover_overlay`/`pressed_overlay` on interaction, no border ever — same
/// idle/hover/pressed palette as `ButtonVariant::Ghost`
/// (`HyprnuxTheme::button_style`), reimplemented here rather than reused
/// because that helper always draws at `radii_for(SurfaceLevel::Regular)`
/// (12px) — this needs `corner` set per call site to exactly match the
/// frame it sits flush against (see [`NumberInputStyle`]'s doc), which
/// isn't expressible through the shared variant. `width`/`height` are the
/// button's own fixed size (independent, not forced square — `NumberInputStyle::MacOs`'s
/// stepper cells are wider than they are tall), so it can be flush with the
/// frame's edge on every side it touches.
///
/// Keyboard-focusable via [`focusable`] at [`max_corner_radius`] of
/// `corner`; `on_press: None` (min/max already reached) makes it a
/// transparent passthrough — not a Tab stop at all, same as every other
/// `on_press: Option` control in this crate.
#[allow(clippy::too_many_arguments)]
fn stepper_button<'a, Message: Clone + 'a>(
    icon: IconName,
    on_press: Option<Message>,
    corner: iced::border::Radius,
    width: f32,
    height: f32,
    icon_size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    use iced::widget::button::{Status, Style};

    let colors = *theme.colors();
    let style = move |_theme: &Theme, status: Status| {
        let background = match status {
            Status::Active => Color::TRANSPARENT,
            Status::Hovered => colors.hover_overlay,
            Status::Pressed => colors.pressed_overlay,
            Status::Disabled => Color::TRANSPARENT,
        };
        Style {
            background: Some(background.into()),
            text_color: if status == Status::Disabled {
                colors.text_disabled
            } else {
                colors.text_primary
            },
            border: iced::Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: corner,
            },
            shadow: iced::Shadow::default(),
            snap: true,
        }
    };

    let activate = on_press.clone();
    let button = iced_button(
        container(icon_text(icon, icon_size))
            .center_x(Length::Fixed(width))
            .center_y(Length::Fixed(height)),
    )
    .padding(0)
    .style(style)
    .on_press_maybe(on_press);
    focusable(button, activate, max_corner_radius(corner), theme)
}

/// A short vertical hairline (`border_subtle`), inset from `field_height` on
/// both ends — the divider between a value and a ghost stepper button in
/// [`NumberInputStyle::Inline`]/[`NumberInputStyle::Ios`].
fn vertical_hairline<'a, Message: 'a>(
    field_height: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;
    let inset = theme.spacing().xs;
    container(rule::vertical(1).style(move |_theme: &Theme| rule::Style {
        color,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }))
    .height(Length::Fixed((field_height - inset * 2.0).max(0.0)))
    .into()
}

/// A short horizontal hairline (`border_subtle`), inset from `width` on
/// both ends — the divider between the up/down halves of
/// [`NumberInputStyle::MacOs`]'s stepper control.
fn horizontal_hairline<'a, Message: 'a>(width: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let color = theme.colors().border_subtle;
    let inset = theme.spacing().xxs;
    container(
        rule::horizontal(1).style(move |_theme: &Theme| rule::Style {
            color,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        }),
    )
    .width(Length::Fixed((width - inset * 2.0).max(0.0)))
    .into()
}

/// [`NumberInputStyle::Inline`] — one field frame,
/// `[ − | value suffix | + ]`, hairline dividers, ghost stepper ends cut to
/// the frame's own corner radius (`border::left`/`border::right`) so their
/// hover highlight never overshoots the frame's rounded corners.
fn number_input_inline<'a, Message: Clone + 'a>(
    display: &str,
    on_dec: Option<Message>,
    on_inc: Option<Message>,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let h = theme.sizing().input_height;
    let icon_size = theme.sizing().icon_small;
    let radius = theme.radii_for(SurfaceLevel::Thick);

    let dec_btn = stepper_button(
        IconName::Minus,
        on_dec,
        border::left(radius),
        h,
        h,
        icon_size,
        theme,
    );
    let inc_btn = stepper_button(
        IconName::Plus,
        on_inc,
        border::right(radius),
        h,
        h,
        icon_size,
        theme,
    );

    let value = container(
        text(display.to_string())
            .font(theme.text_at_weight(theme.typography().weights.regular))
            .size(theme.typography().body)
            .style(theme.text_style(number_value_ink(theme, disabled))),
    )
    .padding([0.0, theme.spacing().sm])
    .center_y(Length::Fixed(h));

    container(
        row![
            dec_btn,
            vertical_hairline(h, theme),
            value,
            vertical_hairline(h, theme),
            inc_btn
        ]
        .align_y(iced::Alignment::Center),
    )
    .style(number_frame_style(theme, radius, disabled))
    .height(Length::Fixed(h))
    .into()
}

/// [`NumberInputStyle::MacOs`] — a single-frame value field (right-aligned
/// value + suffix) and, a small gap to its right, a separate compact
/// up/down stepper control in its own small-radius frame (`NSStepper`
/// beside its text field).
fn number_input_macos<'a, Message: Clone + 'a>(
    display: &str,
    on_dec: Option<Message>,
    on_inc: Option<Message>,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let h = theme.sizing().input_height;
    let icon_size = theme.sizing().icon_small;
    // A fixed minimum width so the right-aligned value has visible room to
    // sit away from the field's leading edge, wide enough for a
    // "1234.5 px"-shaped value without this primitive taking an explicit
    // width parameter.
    let field_width = theme.typography().body * 7.0;
    let stepper_width = theme.sizing().icon_medium + theme.spacing().xs;
    let cell_height = h / 2.0;
    let small_radius = theme.radii().small;

    let value_field = container(
        text(display.to_string())
            .font(theme.text_at_weight(theme.typography().weights.regular))
            .size(theme.typography().body)
            .style(theme.text_style(number_value_ink(theme, disabled)))
            .width(Length::Fill)
            .align_x(TextAlignment::Right),
    )
    .width(Length::Fixed(field_width))
    .padding([0.0, theme.spacing().sm])
    .style(number_frame_style(
        theme,
        theme.radii_for(SurfaceLevel::Thick),
        disabled,
    ))
    .center_y(Length::Fixed(h));

    let stepper_style = number_frame_style(theme, small_radius, disabled);

    let up_btn = stepper_button(
        IconName::CaretUp,
        on_inc,
        border::top(small_radius),
        stepper_width,
        cell_height,
        icon_size,
        theme,
    );
    let down_btn = stepper_button(
        IconName::CaretDown,
        on_dec,
        border::bottom(small_radius),
        stepper_width,
        cell_height,
        icon_size,
        theme,
    );
    let stepper = container(column![
        up_btn,
        horizontal_hairline(stepper_width, theme),
        down_btn
    ])
    .style(stepper_style)
    .width(Length::Fixed(stepper_width))
    .height(Length::Fixed(h));

    row![value_field, stepper]
        .spacing(theme.spacing().xxs)
        .align_y(iced::Alignment::Center)
        .into()
}

/// [`NumberInputStyle::Ios`] — the value as plain text (no frame of its
/// own), then one pill-radius capsule "− | +" segmented stepper with a
/// hairline divider (`UIStepper`).
fn number_input_ios<'a, Message: Clone + 'a>(
    display: &str,
    on_dec: Option<Message>,
    on_inc: Option<Message>,
    disabled: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let h = theme.sizing().input_height;
    let icon_size = theme.sizing().icon_small;
    let pill = theme.radii().pill;

    let value = text(display.to_string())
        .font(theme.text_at_weight(theme.typography().weights.regular))
        .size(theme.typography().body)
        .style(theme.text_style(number_value_ink(theme, disabled)));

    let dec_btn = stepper_button(
        IconName::Minus,
        on_dec,
        border::left(pill),
        h,
        h,
        icon_size,
        theme,
    );
    let inc_btn = stepper_button(
        IconName::Plus,
        on_inc,
        border::right(pill),
        h,
        h,
        icon_size,
        theme,
    );

    let capsule_style = number_frame_style(theme, pill, disabled);
    let capsule = container(
        row![dec_btn, vertical_hairline(h, theme), inc_btn].align_y(iced::Alignment::Center),
    )
    .style(capsule_style)
    .height(Length::Fixed(h));

    row![value, capsule]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center)
        .into()
}

/// Format a number, showing decimals only when step has decimals.
fn format_number(value: f64, step: f64) -> String {
    let decimals = decimal_places(step);
    if decimals == 0 {
        format!("{}", value as i64)
    } else {
        format!("{:.prec$}", value, prec = decimals)
    }
}

/// How many decimals `step` has: the precision a value stepped by it shows.
pub(crate) fn decimal_places(step: f64) -> usize {
    let s = format!("{}", step);
    if let Some(pos) = s.find('.') {
        s.len() - pos - 1
    } else {
        0
    }
}
