//! `time_field` — a macOS-style textual time-of-day field: hour `:` minute,
//! plus an AM/PM segment in 12h mode, each independently selectable and
//! editable by typing digits, arrowing, or the mouse wheel. Settings uses it
//! for its manifest `"type": "time"` control (the theme schedule's "dark
//! from 19:00 to 07:00").
//!
//! ## A raw [`Widget`], not a canvas inside [`Focusable`](crate::components::focus::Focusable)
//!
//! A focus-in selects the first segment and a focus-out (or Escape) drops
//! the selection, so focus changes must reset this widget's own segment
//! state. A `Focusable` wrapper can't reach a child's tree state, so
//! `TimeField` implements `operation::Focusable` on its own state:
//! `selected: Option<usize>` is both "is focused" and "which segment", one
//! write for both. It handles all its events (digits, arrows, wheel, Tab
//! between segments) in one `Widget::update`.
//!
//! Drawing uses the renderer's `fill_quad`/`fill_text` directly: every draw
//! depends on live selection state, so a canvas `Cache` would never hit.
//! Two rules hold for that drawing:
//!
//! - Every `fill_text` gets a finite `bounds`: the segment's, colon's or
//!   chevron's own measured box. `fill_text` hands `bounds` to the text
//!   shaper as the wrap size, so an infinite one breaks a line after almost
//!   every glyph.
//! - Icon glyphs are never drawn with `fill_text`: the chevrons
//!   ([`TimeField::chevron_icons`]) are `icons::icon_text` child elements.
//!   The text cache behind `fill_text` keeps the first shaping of a key, so
//!   a glyph drawn before the icon font has loaded keeps a fallback face for
//!   the rest of the process.
//!
//! ## Focus and Tab
//!
//! `TimeField` takes part in Tab/Shift+Tab traversal like every other
//! control, but Tab first moves between its own segments: while another
//! segment remains in the direction of travel, Tab moves the selection and
//! is captured; at the edge segment it is left uncaptured, so
//! `components::focus::navigation()` hands focus to the next widget. A
//! keyboard arrival (`FocusOperation::focus()`, forward or backward) selects
//! the hour; a click selects the segment under the cursor. Unfocus and
//! Escape clear the selection. The selection highlight is the focus
//! indicator, shown for a click as for Tab, like a native time field.

use std::any::Any;
use std::rc::Rc;

use iced::advanced::text::{Alignment as TextAlignment, Renderer as _, Text as CoreText};
use iced::advanced::widget::operation::Focusable as FocusOperation;
use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{layout, mouse, renderer, Clipboard, Layout, Renderer as _, Shell};
use iced::alignment::Vertical;
use iced::keyboard::{self, key};
use iced::touch;
use iced::widget::container;
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::{
    Alignment, Background, Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle,
    Shadow, Size,
};

use crate::icons::{icon_text, IconName};
use crate::internal::text_fade::line_width;
use crate::theme::{HyprnuxTheme, SurfaceLevel};

// ---------------------------------------------------------------------
// Pure logic — digit entry, 12h/24h conversion, minute stepping with carry,
// AM/PM toggle. No widget/message/renderer involved; see `tests` below.
// ---------------------------------------------------------------------

/// One of the up-to-three fields inside a [`time_field`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment {
    Hour,
    Minute,
    AmPm,
}

/// The segments a field shows, in display order — `[Hour, Minute]` for
/// 24h, `[Hour, Minute, AmPm]` for 12h.
fn segments_for(hour12: bool) -> &'static [Segment] {
    const H24: [Segment; 2] = [Segment::Hour, Segment::Minute];
    const H12: [Segment; 3] = [Segment::Hour, Segment::Minute, Segment::AmPm];
    if hour12 {
        &H12
    } else {
        &H24
    }
}

/// 24h `hour` (`0..=23`) to 12h display: `(1..=12, is_pm)`. `0` (midnight)
/// is `(12, false)` ("12 AM"), `12` (noon) is `(12, true)` ("12 PM").
fn to_12h(hour24: u8) -> (u8, bool) {
    let is_pm = hour24 >= 12;
    let h = hour24 % 12;
    let h = if h == 0 { 12 } else { h };
    (h, is_pm)
}

/// Inverse of [`to_12h`]: a 12h display value (`1..=12`) plus its meridiem
/// back to a 24h `hour`. `(12, false)` ("12 AM") is `0`; `(12, true)`
/// ("12 PM") is `12`.
fn to_24h(hour12: u8, is_pm: bool) -> u8 {
    let h = hour12 % 12;
    if is_pm {
        h + 12
    } else {
        h
    }
}

/// Whether typing `digit` (`0..=9`) as the *first* character of a numeral
/// segment ranging `min..=max` still has at least one valid two-digit
/// completion (`digit` followed by some second digit `0..=9`) — `false`
/// means the segment should commit immediately with `digit` alone as its
/// whole value rather than wait for a second keystroke. Derived, not
/// hand-tuned: the two-digit candidates for `digit` span
/// `[digit*10, digit*10+9]`, so a completion exists iff that span
/// intersects `[min, max]`. This gives the thresholds "hours ≥ 3 in 24h,
/// ≥ 2 in 12h; minutes ≥ 6" — see the `tests` module for the worked cases.
fn has_second_digit_completion(digit: u8, min: u8, max: u8) -> bool {
    let low = digit * 10;
    let high = low + 9;
    high >= min && low <= max
}

/// Result of typing one digit into a numeral segment — see [`enter_digit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DigitEntry {
    /// Waiting for a second digit — the segment shows `.0` alone so far.
    Provisional(u8),
    /// A full value committed — either the second digit completed a
    /// two-digit value (clamped to `min..=max`, in case the specific pair
    /// typed doesn't land in range — see this function's own doc), or the
    /// first digit alone had no valid continuation ([`has_second_digit_completion`]).
    Committed(u8),
}

/// Applies one typed `digit` to `provisional` (`None` if this is the first
/// digit typed since the segment was selected) for a numeral segment
/// ranging `min..=max`. Pure state machine — no widget/message involved.
/// A second digit that overflows `max` (e.g. provisional `2`, then `9`, on
/// a 24h hour: `29`) clamps rather than rejects: the value always stays
/// valid.
fn enter_digit(provisional: Option<u8>, digit: u8, min: u8, max: u8) -> DigitEntry {
    match provisional {
        None => {
            if has_second_digit_completion(digit, min, max) {
                DigitEntry::Provisional(digit)
            } else {
                DigitEntry::Committed(digit.clamp(min, max))
            }
        }
        Some(first) => DigitEntry::Committed((first * 10 + digit).clamp(min, max)),
    }
}

/// [`enter_digit`]'s outcome bridged into a full 24h `(hour, minute)` pair —
/// the other segment's value passes through unchanged. `committed: Some`
/// means `on_change` should fire and the field should auto-advance.
struct DigitOutcome {
    provisional: Option<u8>,
    committed: Option<(u8, u8)>,
}

/// Applies one typed `digit` to `segment` — see [`DigitOutcome`]. `current`
/// is the last-committed 24h value (a caller with `value: None` substitutes
/// a `(0, 0)` baseline — see [`time_field`]'s doc).
fn type_digit(
    segment: Segment,
    hour12: bool,
    current: (u8, u8),
    provisional: Option<u8>,
    digit: u8,
) -> DigitOutcome {
    let (h, m) = current;
    match segment {
        Segment::Minute => match enter_digit(provisional, digit, 0, 59) {
            DigitEntry::Provisional(d) => DigitOutcome {
                provisional: Some(d),
                committed: None,
            },
            DigitEntry::Committed(new_m) => DigitOutcome {
                provisional: None,
                committed: Some((h, new_m)),
            },
        },
        Segment::Hour if hour12 => {
            let (_, is_pm) = to_12h(h);
            match enter_digit(provisional, digit, 1, 12) {
                DigitEntry::Provisional(d) => DigitOutcome {
                    provisional: Some(d),
                    committed: None,
                },
                DigitEntry::Committed(new_h12) => DigitOutcome {
                    provisional: None,
                    committed: Some((to_24h(new_h12, is_pm), m)),
                },
            }
        }
        Segment::Hour => match enter_digit(provisional, digit, 0, 23) {
            DigitEntry::Provisional(d) => DigitOutcome {
                provisional: Some(d),
                committed: None,
            },
            DigitEntry::Committed(new_h) => DigitOutcome {
                provisional: None,
                committed: Some((new_h, m)),
            },
        },
        Segment::AmPm => DigitOutcome {
            provisional: None,
            committed: None,
        },
    }
}

/// `a`/`A` sets AM, `p`/`P` sets PM — direct set, not a toggle (see
/// [`toggle_am_pm`] for the arrow-key/wheel form).
fn set_am_pm(current: (u8, u8), pm: bool) -> (u8, u8) {
    let (h, m) = current;
    let (h12, _) = to_12h(h);
    (to_24h(h12, pm), m)
}

/// ↑/↓ on the AM/PM segment — flips the meridiem, keeping the same 12h
/// display hour (so `12:00 AM` ↑ is `12:00 PM`, not `0:00 PM`).
fn toggle_am_pm(current: (u8, u8)) -> (u8, u8) {
    let (h, m) = current;
    let (h12, is_pm) = to_12h(h);
    (to_24h(h12, !is_pm), m)
}

/// Minutes in a day: the length of the circle [`step_time_of_day`] walks.
const MINUTES_PER_DAY: i32 = 24 * 60;

/// One ↑/↓ (`delta` = `+1`/`-1`) or wheel step on the minute segment, on the whole
/// time of day: the minute carries into the hour, midnight wraps around the 24h
/// day (`23:45` ↑ is `00:00`, `00:00` ↓ is `23:45`), and in 12h display AM/PM
/// follows because the computation is on the 24h value.
///
/// The `step` grid is counted from midnight (`00:00`, `00:step`, `00:2*step`, …).
/// ↑ goes to the first grid point strictly after `current`, ↓ to the last one
/// strictly before it: `19:37` ↑ is `19:45` and ↓ is `19:30` at step 15, while a
/// value already on the grid moves one full step. When `step` does not divide
/// 1440 minutes, the last grid point of the day is shorter than a step: ↑ from it
/// lands on `00:00`, and ↓ from `00:00` lands on it, so the wrap always lands on
/// the midnight-counted grid in the direction of travel.
fn step_time_of_day(current: (u8, u8), step: u8, delta: i32) -> (u8, u8) {
    let step = step.max(1) as i32;
    let total = (current.0 as i32 % 24) * 60 + (current.1 as i32 % 60);
    let target = if delta >= 0 {
        let next = (total / step + 1) * step;
        if next >= MINUTES_PER_DAY {
            0
        } else {
            next
        }
    } else {
        // `total - 1` wraps `00:00` to `23:59`, whose grid floor is the last
        // grid point of the previous day.
        (total - 1).rem_euclid(MINUTES_PER_DAY) / step * step
    };
    ((target / 60) as u8, (target % 60) as u8)
}

/// One ↑/↓ step on a 24h hour (`0..=23`), wrapping at both ends.
fn step_hour24(value: u8, delta: i32) -> u8 {
    (value as i32 + delta).rem_euclid(24) as u8
}

/// One ↑/↓ step on a 12h display hour (`1..=12`), wrapping — `12` up is
/// `1`, `1` down is `12` — without crossing the meridiem (see
/// [`step_value`]'s own Hour/`hour12` arm for why AM/PM stays fixed here).
fn step_hour12(value12: u8, delta: i32) -> u8 {
    let zero_based = (value12 % 12) as i32;
    let stepped = (zero_based + delta).rem_euclid(12);
    if stepped == 0 {
        12
    } else {
        stepped as u8
    }
}

/// The segment a stepper chevron acts on: the selected one, or the minute segment
/// when none is selected, so an unfocused field steps the time of day.
fn stepped_segment(segs: &[Segment], selected: Option<usize>) -> Segment {
    selected
        .and_then(|index| segs.get(index).copied())
        .unwrap_or(Segment::Minute)
}

/// ↑/↓ (or the mouse wheel) on `segment` — see each helper's own doc for
/// the exact wrap/step rule per segment kind. Only the minute segment moves the
/// whole time of day ([`step_time_of_day`]); hour and AM/PM leave the minutes alone.
fn step_value(
    segment: Segment,
    hour12: bool,
    current: (u8, u8),
    step_minutes: u8,
    delta: i32,
) -> (u8, u8) {
    let (h, m) = current;
    match segment {
        Segment::Minute => step_time_of_day(current, step_minutes, delta),
        Segment::Hour if hour12 => {
            let (h12, is_pm) = to_12h(h);
            (to_24h(step_hour12(h12, delta), is_pm), m)
        }
        Segment::Hour => (step_hour24(h, delta), m),
        Segment::AmPm => toggle_am_pm(current),
    }
}

/// A `key::Key::Character`'s single ASCII digit, if it is exactly one.
fn single_digit(s: &str) -> Option<u8> {
    let mut chars = s.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    c.to_digit(10).map(|d| d as u8)
}

// ---------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------

/// Caller-supplied "AM"/"PM" strings — this crate has no i18n of its own
/// (same convention as `components::EditableListLabels`/`KeyLabels`).
#[derive(Debug, Clone)]
pub struct TimeLabels {
    pub am: String,
    pub pm: String,
}

/// Visual style for [`time_field`] — the `--time-field-style 1|2|3` A/B in
/// the showcase's Form Controls page. Default `Stepper`: adjusting is
/// obvious with the mouse, and the keyboard behaves exactly as in `Inline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeFieldStyle {
    /// `1` — one input frame, the same fill/border/radius/hover-
    /// focus-border tokens as `primitives::text_field`. The selected
    /// segment is an accent-tinted rounded highlight behind its digits.
    Inline,
    /// `2` (default) — [`Self::Inline`] plus a compact vertical up/down
    /// stepper (two small chevrons) on the right edge, acting on the
    /// selected segment, or on the minute segment when nothing is selected.
    #[default]
    Stepper,
    /// `3` — each segment in its own small rounded box sharing the input
    /// fill/border tokens; the selected box gets the focus/accent border
    /// instead of a highlight fill.
    Segmented,
}

/// [`time_field_styled`] at [`TimeFieldStyle::default`] — see that function
/// for the style-selectable form.
pub fn time_field<'a, Message: 'a>(
    value: Option<(u8, u8)>,
    hour12: bool,
    step_minutes: u8,
    labels: &TimeLabels,
    on_change: impl Fn((u8, u8)) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    time_field_styled(
        value,
        hour12,
        step_minutes,
        labels,
        on_change,
        TimeFieldStyle::default(),
        theme,
    )
}

/// [`time_field`] at an explicit [`TimeFieldStyle`].
///
/// `value` is the last-committed 24h `(hour, minute)`; `None` shows
/// placeholder dashes (`"--:--"`) until the field is edited. Editing a
/// `None` field (typing, arrowing, wheel) treats it as if it started at
/// `00:00` — there is no "half-valid" intermediate the caller ever sees:
/// `on_change` only ever fires with a fully valid pair.
///
/// `hour12` shows a 1-12 + AM/PM segment instead of 0-23; the value
/// `on_change` emits is always 24h regardless.
///
/// `step_minutes` (clamped `1..=30`) is the ↑/↓/wheel step on the minute
/// segment — the manifest schema's own docs suggest `15`. The minute step moves the
/// time of day, so it carries into the hour, across midnight and across AM/PM
/// (`19:45` ↑ is `20:00`); see [`step_time_of_day`] for the grid rule.
pub fn time_field_styled<'a, Message: 'a>(
    value: Option<(u8, u8)>,
    hour12: bool,
    step_minutes: u8,
    labels: &TimeLabels,
    on_change: impl Fn((u8, u8)) -> Message + 'a,
    style: TimeFieldStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    TimeField::new(
        value,
        hour12,
        step_minutes,
        labels,
        style,
        Some(Rc::new(on_change)),
        theme,
    )
    .into()
}

/// [`time_field_disabled_styled`] at [`TimeFieldStyle::default`].
pub fn time_field_disabled<'a, Message: 'a>(
    value: Option<(u8, u8)>,
    hour12: bool,
    labels: &TimeLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    time_field_disabled_styled(value, hour12, labels, TimeFieldStyle::default(), theme)
}

/// A visually disabled [`time_field_styled`] (no `on_change`) — dimmed like
/// `pick_list_disabled`/`themed_trigger_disabled` (fill alpha × 0.6,
/// `text_disabled` ink, `border_subtle` left unscaled), never focusable
/// (skipped by Tab traversal, the same "no message to activate with" rule
/// every disabled control here follows), no interaction of any kind —
/// `Widget::update`'s very first line returns immediately when `on_change`
/// is `None`. [`TimeFieldStyle::Stepper`]'s chevrons stay, dimmed and inert,
/// so the field keeps the width of its enabled form and a setting switching
/// between active and inactive doesn't move its row.
pub fn time_field_disabled_styled<'a, Message: 'a>(
    value: Option<(u8, u8)>,
    hour12: bool,
    labels: &TimeLabels,
    style: TimeFieldStyle,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    TimeField::new(value, hour12, 15, labels, style, None, theme).into()
}

// ---------------------------------------------------------------------
// Showcase-only QA hook — `--time-field-select hour|minute|ampm`
// ---------------------------------------------------------------------

/// QA-only marker (showcase `--time-field-select`) for [`time_field_select`]
/// — which segment to select on the target instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeFieldSegmentArg {
    Hour,
    Minute,
    AmPm,
}

impl TimeFieldSegmentArg {
    fn ordinal(self) -> usize {
        match self {
            Self::Hour => 0,
            Self::Minute => 1,
            Self::AmPm => 2,
        }
    }
}

/// One-shot QA `Task`: selects `segment` on the `target`-th [`time_field`]
/// instance in the widget tree (0-indexed **among `time_field` instances
/// only** — contrast `components::focus::focus_index`, which counts every
/// `operation::Focusable` widget but can't pick an internal segment). A
/// segment with no ordinal on that instance (e.g. `AmPm` against a 24h
/// field) clamps to the last one it has. Uses `operation::Operation::
/// custom`'s type-erased `&mut dyn Any` hook — the same mechanism
/// `components::focus::focus_index`'s sibling `FocusIndex` uses for
/// `operation::Focusable`, generalized here since "select a specific
/// internal segment" isn't expressible through that trait at all. Combine
/// with `--page form-controls` (this crate's own convention — see
/// `focus_index`'s doc) since the target instance must already exist in
/// the current page's widget tree.
///
/// Returns `true` iff a `target`-th `time_field` instance existed in the
/// tree when this ran, so a caller can tell "the page hasn't laid out its
/// widgets yet" from "found it, selected the segment". A caller retries —
/// re-issuing this same `Task` on every tick — until it sees `true` (or
/// gives up after its own cap); see `examples/showcase/main.rs`'s `pending_time_field_select` for
/// the shipped convention. Unlike [`focus_index`](crate::components::focus::focus_index)
/// (generic over the caller's own `Message`, since it never needs to report
/// anything back — see that function's doc), this one is concrete over
/// `bool`: `TimeFieldSelect` implements `operation::Operation<bool>`
/// directly (not `impl<T> Operation<T>`, `FocusIndex`'s own shape) so its
/// `finish()` can hand a real, data-carrying `Outcome::Some(bool)` back
/// through `iced_runtime::task::widget`'s channel — a blanket `impl<T>`
/// couldn't return a meaningful per-`T` value from one shared function
/// body. A caller wanting it as their own `Message` maps it directly:
/// `time_field_select(0, segment).map(Message::TimeFieldSelectResult)`.
pub fn time_field_select(target: usize, segment: TimeFieldSegmentArg) -> iced::Task<bool> {
    widget::operate(TimeFieldSelect {
        target,
        current: 0,
        segment,
        found: false,
    })
}

struct TimeFieldSelect {
    target: usize,
    current: usize,
    segment: TimeFieldSegmentArg,
    /// Set once `custom` actually reaches the `target`-th instance — see
    /// [`time_field_select`]'s own doc for why this is reported back via
    /// `finish()` instead of silently discarded like `FocusIndex`'s own
    /// (`Operation<T>`-generic, `Outcome::None`-only) shape.
    found: bool,
}

impl Operation<bool> for TimeFieldSelect {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
        operate(self);
    }

    fn custom(&mut self, _id: Option<&widget::Id>, _bounds: Rectangle, state: &mut dyn Any) {
        if let Some(state) = state.downcast_mut::<TimeFieldState>() {
            if self.current == self.target {
                let len = segments_for(state.hour12).len();
                let index = self.segment.ordinal().min(len.saturating_sub(1));
                state.selected = Some(index);
                state.provisional = None;
                self.found = true;
            }
            self.current += 1;
        }
    }

    fn finish(&self) -> widget::operation::Outcome<bool> {
        widget::operation::Outcome::Some(self.found)
    }
}

// ---------------------------------------------------------------------
// Widget
// ---------------------------------------------------------------------

/// Which part of the field a hit-test landed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Segment(usize),
    StepUp,
    StepDown,
}

/// Per-widget-tree state — see the module doc's "Why a raw `Widget`"
/// section for why this single struct owns both focus and segment
/// selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct TimeFieldState {
    /// `None` — not focused, no segment selected (the two are the same
    /// thing here, see the module doc). `Some(index)` indexes into
    /// `segments_for(hour12)`.
    selected: Option<usize>,
    /// The first digit typed into the selected numeral segment, still
    /// waiting for a second one to complete it — see [`enter_digit`].
    provisional: Option<u8>,
    /// Whole-field hover (`CursorMoved`/`CursorLeft`) — drives the outer
    /// frame's hover border (`Inline`/`Stepper`) and, uniformly, every
    /// box's idle→hover border in `Segmented`.
    hovered: bool,
    /// Which [`TimeFieldStyle::Stepper`] chevron half (if any) the cursor
    /// currently sits over — `Some(true)` = up, `Some(false)` = down —
    /// driving that half's hover tint. `None` for every other style/hit.
    chevron_hover: Option<bool>,
    /// Which chevron half (if any) is currently pressed (mouse/touch down,
    /// not yet released) — a stronger tint than `chevron_hover` alone,
    /// cleared on release/leave.
    chevron_pressed: Option<bool>,
    /// Refreshed on every `operate()` call from the live widget's own
    /// `hour12` — lets [`TimeFieldSelect::custom`] clamp a requested
    /// segment ordinal to this instance's real segment count without a
    /// second, non-`'static` payload type (`dyn Any` requires `'static`,
    /// so a struct borrowing `hour12` by reference can't be used there).
    hour12: bool,
}

impl FocusOperation for TimeFieldState {
    fn is_focused(&self) -> bool {
        self.selected.is_some()
    }

    fn focus(&mut self) {
        // A keyboard arrival selects the first segment, whether it came from
        // `focus_next` (Tab) or `focus_previous` (Shift+Tab); see the module
        // doc.
        self.selected = Some(0);
        self.provisional = None;
    }

    fn unfocus(&mut self) {
        self.selected = None;
        self.provisional = None;
    }
}

/// Resolved theme tokens, captured once at construction — the same
/// "capture from `HyprnuxTheme` at construction, never from `draw`'s own
/// generic `theme` parameter" convention `stepped_slider`/`themed_trigger`
/// document.
struct FieldTokens {
    fill: Color,
    border_idle: Color,
    border_hover: Color,
    border_focus: Color,
    highlight: Color,
    digit_ink: Color,
    placeholder_ink: Color,
    colon_ink: Color,
    chevron_ink: Color,
    /// [`TimeFieldStyle::Stepper`]'s per-half hover/pressed background tint
    /// — `theme.colors().hover_overlay`/`.pressed_overlay`, the same tokens
    /// `components::lists::list_row_pressable` uses for the identical
    /// idle/hover/pressed shape.
    chevron_hover_tint: Color,
    chevron_pressed_tint: Color,
    digit_font: Font,
    label_font: Font,
    digit_size: f32,
    label_size: f32,
    chevron_icon_size: f32,
    frame_radius: f32,
    box_radius: f32,
    height: f32,
    box_inset: f32,
}

fn build_tokens(theme: &HyprnuxTheme, dim: bool) -> FieldTokens {
    let colors = theme.colors();
    let tint = theme.surface_tint_for(SurfaceLevel::Thick);
    let alpha = theme.resolve_tier_alpha(SurfaceLevel::Thick) * if dim { 0.6 } else { 1.0 };
    let fill = Color {
        r: tint.r,
        g: tint.g,
        b: tint.b,
        a: alpha,
    };
    let ink = if dim {
        colors.text_disabled
    } else {
        colors.text_primary
    };
    let secondary_ink = if dim {
        colors.text_disabled
    } else {
        colors.text_secondary
    };
    FieldTokens {
        fill,
        border_idle: colors.border_subtle,
        border_hover: colors.border_emphasis,
        border_focus: colors.border_focus,
        // 18% alpha accent fill — the same literal `nav_item`'s selected
        // pill uses (`HyprnuxTheme::selection_fill`, a fixed literal, not
        // a token).
        highlight: Color {
            a: 0.18,
            ..colors.accent
        },
        digit_ink: ink,
        placeholder_ink: theme.placeholder_ink(),
        colon_ink: secondary_ink,
        chevron_ink: secondary_ink,
        digit_font: theme.fonts().mono,
        label_font: theme.fonts().text,
        digit_size: theme.typography().mono,
        label_size: theme.typography().body,
        // `input_height / 2 - 4`: a glyph sized off `sizing().icon_small`
        // overlaps the two chevron halves — this instead shrinks with the
        // half-cell itself (`draw`'s own chevron rects are each exactly
        // `height / 2` tall), leaving a small margin so the glyph never
        // touches the divider or the field's own top/bottom edge.
        chevron_icon_size: (theme.sizing().input_height / 2.0 - 4.0).max(8.0),
        chevron_hover_tint: colors.hover_overlay,
        chevron_pressed_tint: colors.pressed_overlay,
        frame_radius: theme.radii_for(SurfaceLevel::Regular),
        box_radius: theme.radii().small,
        height: theme.sizing().input_height,
        box_inset: theme.spacing().xxs,
    }
}

/// Fixed layout geometry — computed once at construction from real text
/// measurement ([`line_width`]), so a caller's `theme.text_growth()`/font
/// choice is reflected without this widget hand-rolling its own width
/// formula. All coordinates are local (`0` at the widget's own left edge).
struct FieldGeometry {
    total_width: f32,
    /// Parallel to `segments_for(hour12)`: `(x_start, width)` per segment —
    /// already padded (`box_pad` each side) past the real, measured content
    /// width ([`build_geometry`]'s own `digit_pair_w`/`ampm_w`), so this
    /// doubles as the `bounds.width` `draw` hands `renderer::Renderer::
    /// fill_text` for that segment (never `Size::INFINITE` — see that
    /// function's own doc for the bug this fixes).
    boxes: Vec<(f32, f32)>,
    colon_x: f32,
    /// The colon glyph's own real, measured width (plus a small margin) —
    /// same reasoning as `boxes`' width column.
    colon_width: f32,
    /// `Some` only for [`TimeFieldStyle::Stepper`], enabled or not (a disabled
    /// field draws them dimmed — see [`time_field_disabled_styled`]).
    chevrons: Option<(Rectangle, Rectangle)>,
    divider_x: Option<f32>,
}

fn build_geometry(
    show_chevrons: bool,
    hour12: bool,
    tokens: &FieldTokens,
    labels: &TimeLabels,
    theme: &HyprnuxTheme,
) -> FieldGeometry {
    let segs = segments_for(hour12);
    let pad = theme.spacing().sm;
    let box_pad = theme.spacing().xxs;
    let colon_gap = theme.spacing().xxs;
    let ampm_gap = theme.spacing().xs;

    let digit_pair_w = line_width("00", tokens.digit_font, tokens.digit_size);
    let colon_w = line_width(":", tokens.digit_font, tokens.digit_size);
    let ampm_w = line_width(&labels.am, tokens.label_font, tokens.label_size).max(line_width(
        &labels.pm,
        tokens.label_font,
        tokens.label_size,
    ));

    let mut boxes = Vec::with_capacity(segs.len());
    let mut x = pad;
    let mut colon_x = 0.0;
    for &seg in segs {
        let content_w = match seg {
            Segment::Hour | Segment::Minute => digit_pair_w,
            Segment::AmPm => ampm_w,
        };
        let box_w = content_w + box_pad * 2.0;
        boxes.push((x, box_w));
        x += box_w;
        match seg {
            Segment::Hour => {
                x += colon_gap;
                colon_x = x + colon_w / 2.0;
                x += colon_w + colon_gap;
            }
            Segment::Minute => {
                if hour12 {
                    x += ampm_gap;
                }
            }
            Segment::AmPm => {}
        }
    }
    let content_end = x + pad;

    let (chevrons, divider_x, total_width) = if show_chevrons {
        let chevron_w = theme.sizing().icon_medium + theme.spacing().xs;
        let up = Rectangle::new(
            Point::new(content_end, 0.0),
            Size::new(chevron_w, tokens.height / 2.0),
        );
        let down = Rectangle::new(
            Point::new(content_end, tokens.height / 2.0),
            Size::new(chevron_w, tokens.height / 2.0),
        );
        (Some((up, down)), Some(content_end), content_end + chevron_w)
    } else {
        (None, None, content_end)
    };

    FieldGeometry {
        total_width,
        boxes,
        colon_x,
        // A small margin past the exact measured width — belt-and-
        // suspenders against the exact bug `build_geometry`'s own doc
        // describes (a bounds width equal to or narrower than the shaped
        // glyphs' own width).
        colon_width: colon_w + box_pad,
        chevrons,
        divider_x,
    }
}

/// One [`TimeFieldStyle::Stepper`] chevron, pre-sized and centered to
/// exactly `cell` — see [`TimeField::chevron_icons`]'s own doc for why this
/// is a real `icon_text` `Element` rather than a hand-drawn glyph.
/// `container`'s own `align_x`/`align_y` centering is what `components::
/// window_chrome`'s glyph-centering fix and `components::layout::nav_item`
/// both already lean on for the identical "a `Length::Shrink` child inside
/// a fixed-size box" problem (see `hyprnux-ui`'s CONTRIBUTING.md, "iced 0.14
/// traps").
fn chevron_icon_element<'a, Message: 'a>(
    glyph: IconName,
    tokens: &FieldTokens,
    cell: Size,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    container(
        icon_text(glyph, tokens.chevron_icon_size).style(theme.text_style(tokens.chevron_ink)),
    )
    .width(Length::Fixed(cell.width))
    .height(Length::Fixed(cell.height))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .into()
}

/// `(text, is_placeholder)` for `seg` given the last-committed `value`,
/// the currently-selected segment's own `provisional` digit (if any), and
/// whether `seg` itself is the selected one.
fn segment_display(
    seg: Segment,
    hour12: bool,
    value: Option<(u8, u8)>,
    provisional: Option<u8>,
    is_selected: bool,
    labels: &TimeLabels,
) -> (String, bool) {
    if is_selected && seg != Segment::AmPm {
        if let Some(d) = provisional {
            return (d.to_string(), false);
        }
    }
    let Some((h, m)) = value else {
        return ("--".to_string(), true);
    };
    match seg {
        // 12 h shows the hour without a leading zero ("7:00 PM", as on
        // macOS, iOS and Windows); 24 h keeps it ("07:00").
        Segment::Hour if hour12 => (to_12h(h).0.to_string(), false),
        Segment::Hour => (format!("{h:02}"), false),
        Segment::Minute => (format!("{m:02}"), false),
        Segment::AmPm => {
            let is_pm = to_12h(h).1;
            (
                if is_pm {
                    labels.pm.clone()
                } else {
                    labels.am.clone()
                },
                false,
            )
        }
    }
}

/// The caller's `on_change` closure, type-erased — factored into its own
/// alias (rather than an inline `Option<Rc<dyn Fn(..) -> Message + 'a>>` at
/// every use site) purely to keep clippy's `type_complexity` lint quiet,
/// the same reason `components::focus`'s own `KeyHandler` alias exists.
type OnChange<'a, Message> = Rc<dyn Fn((u8, u8)) -> Message + 'a>;

struct TimeField<'a, Message> {
    value: Option<(u8, u8)>,
    hour12: bool,
    step_minutes: u8,
    labels: TimeLabels,
    /// Whether this instance renders per-segment boxes ([`TimeFieldStyle::
    /// Segmented`]) or one continuous frame (`Inline`/`Stepper`) — the only
    /// piece of `style` `draw`/`update` still need directly (chevron
    /// presence already lives in `geometry.chevrons`).
    is_segmented: bool,
    on_change: Option<OnChange<'a, Message>>,
    tokens: FieldTokens,
    geometry: FieldGeometry,
    /// `Some((up, down))` real, centered icon elements for
    /// [`TimeFieldStyle::Stepper`]'s chevrons — `None` for every other
    /// style. **Real child `Element`s, never a raw
    /// `renderer::Renderer::fill_text` call** — see the module doc's
    /// drawing rules: a raw `fill_text` of an icon glyph can keep a
    /// fallback face for good. Each is pre-sized/centered via `container(..).width(Fixed)
    /// .height(Fixed).align_x/y(Center)` to exactly its own half-cell
    /// (`geometry.chevrons`'s own rect), so this widget's `layout` only
    /// needs to place it, never measure or center it itself.
    #[allow(clippy::type_complexity)]
    chevron_icons: Option<(Element<'a, Message>, Element<'a, Message>)>,
}

impl<'a, Message: 'a> TimeField<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        value: Option<(u8, u8)>,
        hour12: bool,
        step_minutes: u8,
        labels: &TimeLabels,
        style: TimeFieldStyle,
        on_change: Option<OnChange<'a, Message>>,
        theme: &HyprnuxTheme,
    ) -> Self {
        let dim = on_change.is_none();
        let tokens = build_tokens(theme, dim);
        // A disabled `Stepper` keeps its chevrons, dimmed (`tokens`) and
        // inert (`update`/`mouse_interaction` bail out without `on_change`),
        // so it keeps its width (see `time_field_disabled_styled`'s doc).
        let show_chevrons = style == TimeFieldStyle::Stepper;
        let geometry = build_geometry(show_chevrons, hour12, &tokens, labels, theme);
        let chevron_icons = geometry.chevrons.map(|(up, down)| {
            (
                chevron_icon_element(IconName::CaretUp, &tokens, up.size(), theme),
                chevron_icon_element(IconName::CaretDown, &tokens, down.size(), theme),
            )
        });
        Self {
            value,
            hour12,
            step_minutes: step_minutes.clamp(1, 30),
            labels: TimeLabels {
                am: labels.am.clone(),
                pm: labels.pm.clone(),
            },
            is_segmented: style == TimeFieldStyle::Segmented,
            on_change,
            tokens,
            geometry,
            chevron_icons,
        }
    }

    fn hit(&self, local: Point) -> Option<Hit> {
        if let Some((up, down)) = self.geometry.chevrons {
            if up.contains(local) {
                return Some(Hit::StepUp);
            }
            if down.contains(local) {
                return Some(Hit::StepDown);
            }
        }
        for (index, &(x, w)) in self.geometry.boxes.iter().enumerate() {
            if local.x >= x && local.x <= x + w {
                return Some(Hit::Segment(index));
            }
        }
        None
    }
}

impl<'a, Message: 'a> Widget<Message, iced::Theme, iced::Renderer> for TimeField<'a, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<TimeFieldState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(TimeFieldState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.geometry.total_width),
            Length::Fixed(self.tokens.height),
        )
    }

    fn children(&self) -> Vec<Tree> {
        match &self.chevron_icons {
            Some((up, down)) => vec![Tree::new(up), Tree::new(down)],
            None => Vec::new(),
        }
    }

    fn diff(&self, tree: &mut Tree) {
        match &self.chevron_icons {
            Some((up, down)) => tree.diff_children(&[up, down]),
            None => tree.children.clear(),
        }
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let size = Size::new(self.geometry.total_width, self.tokens.height);
        // `chevrons`/`chevron_icons` are always both-`Some` or both-`None`
        // together (built from the same `show_chevrons` in `new`) — see
        // `chevron_icons`'s own doc.
        let children = if let (Some((up_rect, down_rect)), Some((up_el, down_el))) =
            (self.geometry.chevrons, self.chevron_icons.as_mut())
        {
            let up_limits = layout::Limits::new(Size::ZERO, up_rect.size());
            let up_node = up_el
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &up_limits)
                .move_to(up_rect.position());
            let down_limits = layout::Limits::new(Size::ZERO, down_rect.size());
            let down_node = down_el
                .as_widget_mut()
                .layout(&mut tree.children[1], renderer, &down_limits)
                .move_to(down_rect.position());
            vec![up_node, down_node]
        } else {
            Vec::new()
        };
        layout::Node::with_children(size, children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_change.is_some() {
            let bounds = layout.bounds();
            let state = tree.state.downcast_mut::<TimeFieldState>();
            state.hour12 = self.hour12;
            operation.focusable(None, bounds, state);
            operation.custom(None, bounds, state);
        }

        if let Some((up_el, down_el)) = self.chevron_icons.as_mut() {
            let mut children_layouts = layout.children();
            if let Some(child_layout) = children_layouts.next() {
                up_el.as_widget_mut().operate(
                    &mut tree.children[0],
                    child_layout,
                    renderer,
                    operation,
                );
            }
            if let Some(child_layout) = children_layouts.next() {
                down_el.as_widget_mut().operate(
                    &mut tree.children[1],
                    child_layout,
                    renderer,
                    operation,
                );
            }
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Some(on_change) = self.on_change.clone() else {
            return;
        };
        let state = tree.state.downcast_mut::<TimeFieldState>();
        let bounds = layout.bounds();
        let segs = segments_for(self.hour12);
        let current = self.value.unwrap_or((0, 0));

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Mouse(mouse::Event::CursorLeft) => {
                let hovered = cursor.is_over(bounds);
                if state.hovered != hovered {
                    state.hovered = hovered;
                    shell.request_redraw();
                }
                let chevron_hover = cursor.position_over(bounds).and_then(|position| {
                    let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                    match self.hit(local) {
                        Some(Hit::StepUp) => Some(true),
                        Some(Hit::StepDown) => Some(false),
                        _ => None,
                    }
                });
                if state.chevron_hover != chevron_hover {
                    state.chevron_hover = chevron_hover;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(position) = cursor.position_over(bounds) {
                    let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                    if let Some(hit) = self.hit(local) {
                        match hit {
                            Hit::Segment(index) => {
                                state.selected = Some(index);
                                state.provisional = None;
                            }
                            Hit::StepUp | Hit::StepDown => {
                                let seg = stepped_segment(segs, state.selected);
                                let is_up = hit == Hit::StepUp;
                                let delta = if is_up { 1 } else { -1 };
                                state.provisional = None;
                                state.chevron_pressed = Some(is_up);
                                shell.publish(on_change(step_value(
                                    seg,
                                    self.hour12,
                                    current,
                                    self.step_minutes,
                                    delta,
                                )));
                            }
                        }
                    }
                    shell.capture_event();
                    shell.request_redraw();
                } else if state.selected.is_some() {
                    state.selected = None;
                    state.provisional = None;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
                if state.chevron_pressed.is_some() {
                    state.chevron_pressed = None;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if let Some(position) = cursor.position_over(bounds) {
                    let local = Point::new(position.x - bounds.x, position.y - bounds.y);
                    if let Some(Hit::Segment(index)) = self.hit(local) {
                        let y = match delta {
                            mouse::ScrollDelta::Lines { y, .. }
                            | mouse::ScrollDelta::Pixels { y, .. } => *y,
                        };
                        if y.abs() > f32::EPSILON {
                            let seg = segs[index];
                            let dir = if y > 0.0 { 1 } else { -1 };
                            state.provisional = None;
                            shell.publish(on_change(step_value(
                                seg,
                                self.hour12,
                                current,
                                self.step_minutes,
                                dir,
                            )));
                            shell.capture_event();
                            shell.request_redraw();
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if state.selected.is_some() =>
            {
                let index = state.selected.expect("checked by the match guard above");
                let seg = segs[index];
                match key {
                    key::Key::Named(key::Named::Escape) => {
                        state.selected = None;
                        state.provisional = None;
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    key::Key::Named(key::Named::ArrowLeft) => {
                        if index > 0 {
                            state.selected = Some(index - 1);
                            state.provisional = None;
                            shell.request_redraw();
                        }
                        shell.capture_event();
                    }
                    key::Key::Named(key::Named::ArrowRight) => {
                        if index + 1 < segs.len() {
                            state.selected = Some(index + 1);
                            state.provisional = None;
                            shell.request_redraw();
                        }
                        shell.capture_event();
                    }
                    key::Key::Named(key::Named::ArrowUp) => {
                        state.provisional = None;
                        shell.publish(on_change(step_value(
                            seg,
                            self.hour12,
                            current,
                            self.step_minutes,
                            1,
                        )));
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    key::Key::Named(key::Named::ArrowDown) => {
                        state.provisional = None;
                        shell.publish(on_change(step_value(
                            seg,
                            self.hour12,
                            current,
                            self.step_minutes,
                            -1,
                        )));
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    key::Key::Named(key::Named::Backspace) => {
                        if state.provisional.is_some() {
                            state.provisional = None;
                            shell.request_redraw();
                        }
                        shell.capture_event();
                    }
                    key::Key::Named(key::Named::Tab) => {
                        let forward = !modifiers.shift();
                        if forward {
                            if index + 1 < segs.len() {
                                state.selected = Some(index + 1);
                                state.provisional = None;
                                shell.capture_event();
                                shell.request_redraw();
                            }
                            // Else: leave uncaptured so the crate-wide Tab
                            // cycle (`components::focus::navigation`) moves
                            // focus to the next widget on the page — see the
                            // module doc.
                        } else if index > 0 {
                            state.selected = Some(index - 1);
                            state.provisional = None;
                            shell.capture_event();
                            shell.request_redraw();
                        }
                        // Else: leave uncaptured -> Shift+Tab moves out backward.
                    }
                    key::Key::Character(c) => {
                        if seg == Segment::AmPm {
                            match c.as_str() {
                                "a" | "A" => {
                                    shell.publish(on_change(set_am_pm(current, false)));
                                    shell.capture_event();
                                    shell.request_redraw();
                                }
                                "p" | "P" => {
                                    shell.publish(on_change(set_am_pm(current, true)));
                                    shell.capture_event();
                                    shell.request_redraw();
                                }
                                _ => {}
                            }
                        } else if let Some(digit) = single_digit(c) {
                            let outcome =
                                type_digit(seg, self.hour12, current, state.provisional, digit);
                            state.provisional = outcome.provisional;
                            if let Some(new_value) = outcome.committed {
                                shell.publish(on_change(new_value));
                                if index + 1 < segs.len() {
                                    state.selected = Some(index + 1);
                                }
                            }
                            shell.capture_event();
                            shell.request_redraw();
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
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
        let state = tree.state.downcast_ref::<TimeFieldState>();
        let bounds = layout.bounds();
        let segs = segments_for(self.hour12);
        // Every `fill_text` below clips to this field's own bounds (never
        // the ambient `viewport`) — nothing draws outside the field: a
        // glyph that somehow shapes larger than
        // its own box (a font-metrics surprise, not something this widget
        // can rule out in advance) is cut off at the field's own edge
        // instead of spilling into whatever sits above/below it on the
        // page.
        let clip = bounds.intersection(viewport).unwrap_or(bounds);

        if !self.is_segmented {
            let frame_bounds = Rectangle::new(
                Point::new(bounds.x, bounds.y),
                Size::new(self.geometry.total_width, self.tokens.height),
            );
            let border_color = if state.selected.is_some() {
                self.tokens.border_focus
            } else if state.hovered {
                self.tokens.border_hover
            } else {
                self.tokens.border_idle
            };
            let border_width = if state.selected.is_some() { 2.0 } else { 1.0 };
            renderer.fill_quad(
                renderer::Quad {
                    bounds: frame_bounds,
                    border: Border {
                        color: border_color,
                        width: border_width,
                        radius: self.tokens.frame_radius.into(),
                    },
                    shadow: Shadow::default(),
                    snap: true,
                },
                Background::Color(self.tokens.fill),
            );

            if let Some(divider_x) = self.geometry.divider_x {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(
                            Point::new(bounds.x + divider_x, bounds.y + self.tokens.box_inset),
                            Size::new(1.0, self.tokens.height - self.tokens.box_inset * 2.0),
                        ),
                        border: Border::default(),
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(self.tokens.border_idle),
                );
            }
        }

        for (index, &seg) in segs.iter().enumerate() {
            let (x, w) = self.geometry.boxes[index];
            let is_selected = state.selected == Some(index);
            let box_rect = Rectangle::new(
                Point::new(bounds.x + x, bounds.y + self.tokens.box_inset),
                Size::new(w, self.tokens.height - self.tokens.box_inset * 2.0),
            );

            if self.is_segmented {
                let border_color = if is_selected {
                    self.tokens.border_focus
                } else if state.hovered {
                    self.tokens.border_hover
                } else {
                    self.tokens.border_idle
                };
                let border_width = if is_selected { 2.0 } else { 1.0 };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: box_rect,
                        border: Border {
                            color: border_color,
                            width: border_width,
                            radius: self.tokens.box_radius.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(self.tokens.fill),
                );
            } else if is_selected {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: box_rect,
                        border: Border {
                            color: Color::TRANSPARENT,
                            width: 0.0,
                            radius: self.tokens.box_radius.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(self.tokens.highlight),
                );
            }

            let (text_content, is_placeholder) = segment_display(
                seg,
                self.hour12,
                self.value,
                state.provisional,
                is_selected,
                &self.labels,
            );
            let color = if is_placeholder {
                self.tokens.placeholder_ink
            } else {
                self.tokens.digit_ink
            };
            let (font, size) = match seg {
                Segment::AmPm => (self.tokens.label_font, self.tokens.label_size),
                _ => (self.tokens.digit_font, self.tokens.digit_size),
            };
            renderer.fill_text(
                CoreText {
                    content: text_content,
                    // A real, finite box — never `Size::INFINITE` (see this
                    // struct's own doc: the wgpu backend's `Text::Cached`
                    // path, unlike `Paragraph`-based measurement, mis-shapes
                    // an unbounded width and wraps after almost every
                    // glyph). `w` is already the padded, measured segment
                    // width, so nothing here is ever narrower than its own
                    // content.
                    bounds: Size::new(w, self.tokens.height),
                    size: Pixels(size),
                    line_height: LineHeight::default(),
                    font,
                    align_x: TextAlignment::Center,
                    align_y: Vertical::Center,
                    shaping: Shaping::default(),
                    wrapping: Wrapping::None,
                },
                Point::new(bounds.x + x + w / 2.0, bounds.y + self.tokens.height / 2.0),
                color,
                clip,
            );
        }

        // The colon between hour and minute — always present, plain glyph,
        // never part of a box even in `Segmented`.
        renderer.fill_text(
            CoreText {
                content: ":".to_string(),
                bounds: Size::new(self.geometry.colon_width, self.tokens.height),
                size: Pixels(self.tokens.digit_size),
                line_height: LineHeight::default(),
                font: self.tokens.digit_font,
                align_x: TextAlignment::Center,
                align_y: Vertical::Center,
                shaping: Shaping::default(),
                wrapping: Wrapping::None,
            },
            Point::new(
                bounds.x + self.geometry.colon_x,
                bounds.y + self.tokens.height / 2.0,
            ),
            self.tokens.colon_ink,
            clip,
        );

        if let Some((up, down)) = self.geometry.chevrons {
            // Inner divider between the two halves — the outer one
            // (`divider_x`, between the digits and this whole stepper) is
            // drawn above; this second one splits `up`/`down` from each
            // other.
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(bounds.x + up.x, bounds.y + up.y + up.height - 0.5),
                        Size::new(up.width, 1.0),
                    ),
                    border: Border::default(),
                    shadow: Shadow::default(),
                    snap: true,
                },
                Background::Color(self.tokens.border_idle),
            );

            for (rect, is_up) in [(up, true), (down, false)] {
                let cell = Rectangle::new(
                    Point::new(bounds.x + rect.x, bounds.y + rect.y),
                    rect.size(),
                );
                let tint = if state.chevron_pressed == Some(is_up) {
                    Some(self.tokens.chevron_pressed_tint)
                } else if state.chevron_hover == Some(is_up) {
                    Some(self.tokens.chevron_hover_tint)
                } else {
                    None
                };
                if let Some(tint) = tint {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: cell,
                            border: Border::default(),
                            shadow: Shadow::default(),
                            snap: true,
                        },
                        Background::Color(tint),
                    );
                }
            }

            // The glyphs themselves are real child `Element`s
            // (`chevron_icons`/`icons::icon_text`), not a hand-drawn
            // `fill_text` call — see `chevron_icons`'s own doc for why.
            if let Some((up_el, down_el)) = &self.chevron_icons {
                let mut children_layouts = layout.children();
                if let Some(child_layout) = children_layouts.next() {
                    up_el.as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        child_layout,
                        cursor,
                        viewport,
                    );
                }
                if let Some(child_layout) = children_layouts.next() {
                    down_el.as_widget().draw(
                        &tree.children[1],
                        renderer,
                        theme,
                        style,
                        child_layout,
                        cursor,
                        viewport,
                    );
                }
            }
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
        if self.on_change.is_none() {
            return mouse::Interaction::default();
        }
        let bounds = layout.bounds();
        let Some(position) = cursor.position_over(bounds) else {
            return mouse::Interaction::default();
        };
        let local = Point::new(position.x - bounds.x, position.y - bounds.y);
        match self.hit(local) {
            Some(Hit::Segment(_)) => mouse::Interaction::Text,
            Some(Hit::StepUp) | Some(Hit::StepDown) => mouse::Interaction::Pointer,
            None => mouse::Interaction::default(),
        }
    }
}

impl<'a, Message: 'a> From<TimeField<'a, Message>> for Element<'a, Message> {
    fn from(widget: TimeField<'a, Message>) -> Self {
        Element::new(widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- 12h/24h conversion ------------------------------------------------

    #[test]
    fn to_12h_midnight_is_12_am() {
        assert_eq!(to_12h(0), (12, false));
    }

    #[test]
    fn to_12h_noon_is_12_pm() {
        assert_eq!(to_12h(12), (12, true));
    }

    #[test]
    fn to_12h_afternoon_hours() {
        assert_eq!(to_12h(13), (1, true));
        assert_eq!(to_12h(23), (11, true));
    }

    #[test]
    fn to_12h_morning_hours() {
        assert_eq!(to_12h(1), (1, false));
        assert_eq!(to_12h(11), (11, false));
    }

    #[test]
    fn to_24h_is_the_exact_inverse_of_to_12h() {
        for hour24 in 0..24u8 {
            let (h12, pm) = to_12h(hour24);
            assert_eq!(to_24h(h12, pm), hour24, "round-trip failed for {hour24}");
        }
    }

    #[test]
    fn to_24h_noon_and_midnight() {
        assert_eq!(to_24h(12, false), 0);
        assert_eq!(to_24h(12, true), 12);
    }

    // -- digit entry ---------------------------------------------------

    #[test]
    fn has_second_digit_completion_matches_the_tickets_24h_hour_threshold() {
        // "hours ≥ 3 in 24h" commits immediately; below that, waits.
        assert!(has_second_digit_completion(2, 0, 23));
        assert!(!has_second_digit_completion(3, 0, 23));
    }

    #[test]
    fn has_second_digit_completion_matches_the_tickets_12h_hour_threshold() {
        // "≥ 2 in 12h" commits immediately; below that, waits.
        assert!(
            has_second_digit_completion(0, 1, 12),
            "leading zero (01-09) is valid"
        );
        assert!(has_second_digit_completion(1, 1, 12));
        assert!(!has_second_digit_completion(2, 1, 12));
    }

    #[test]
    fn has_second_digit_completion_matches_the_tickets_minute_threshold() {
        // "minutes ≥ 6" commits immediately; below that, waits.
        assert!(has_second_digit_completion(5, 0, 59));
        assert!(!has_second_digit_completion(6, 0, 59));
    }

    #[test]
    fn enter_digit_first_digit_with_no_completion_commits_immediately() {
        assert_eq!(enter_digit(None, 3, 0, 23), DigitEntry::Committed(3));
        assert_eq!(enter_digit(None, 7, 0, 59), DigitEntry::Committed(7));
    }

    #[test]
    fn enter_digit_first_digit_with_a_completion_is_provisional() {
        assert_eq!(enter_digit(None, 2, 0, 23), DigitEntry::Provisional(2));
        assert_eq!(enter_digit(None, 1, 1, 12), DigitEntry::Provisional(1));
    }

    #[test]
    fn enter_digit_second_digit_completes_the_value() {
        assert_eq!(enter_digit(Some(1), 9, 0, 23), DigitEntry::Committed(19));
        assert_eq!(enter_digit(Some(0), 9, 1, 12), DigitEntry::Committed(9));
    }

    #[test]
    fn enter_digit_second_digit_clamps_an_out_of_range_pair() {
        // 29 has no meaning as a 24h hour — clamps to the max instead of
        // producing an invalid value: the value always stays valid.
        assert_eq!(enter_digit(Some(2), 9, 0, 23), DigitEntry::Committed(23));
    }

    #[test]
    fn type_digit_24h_hour_waits_then_completes_and_advances() {
        let outcome = type_digit(Segment::Hour, false, (0, 0), None, 1);
        assert_eq!(outcome.provisional, Some(1));
        assert_eq!(outcome.committed, None);

        let outcome = type_digit(Segment::Hour, false, (0, 0), Some(1), 9);
        assert_eq!(outcome.provisional, None);
        assert_eq!(outcome.committed, Some((19, 0)));
    }

    #[test]
    fn type_digit_24h_hour_single_digit_commit_keeps_the_minute() {
        let outcome = type_digit(Segment::Hour, false, (0, 45), None, 5);
        assert_eq!(outcome.committed, Some((5, 45)));
    }

    #[test]
    fn type_digit_12h_hour_round_trips_through_24h() {
        // Typing "0" then "7" on the hour segment of a 12h field currently
        // showing PM should produce 24h hour 19 (7 PM), not 7.
        let current = (13, 0); // 1:00 PM
        let outcome = type_digit(Segment::Hour, true, current, None, 0);
        assert_eq!(outcome.provisional, Some(0));
        let outcome = type_digit(Segment::Hour, true, current, Some(0), 7);
        assert_eq!(outcome.committed, Some((19, 0)));
    }

    #[test]
    fn type_digit_minute_waits_then_completes() {
        let outcome = type_digit(Segment::Minute, false, (10, 0), None, 3);
        assert_eq!(outcome.provisional, Some(3));
        let outcome = type_digit(Segment::Minute, false, (10, 0), Some(3), 7);
        assert_eq!(outcome.committed, Some((10, 37)));
    }

    #[test]
    fn type_digit_minute_single_digit_commit() {
        let outcome = type_digit(Segment::Minute, false, (10, 0), None, 7);
        assert_eq!(outcome.committed, Some((10, 7)));
    }

    #[test]
    fn type_digit_am_pm_segment_never_commits_from_digits() {
        let outcome = type_digit(Segment::AmPm, true, (5, 0), None, 1);
        assert_eq!(outcome.provisional, None);
        assert_eq!(outcome.committed, None);
    }

    // -- AM/PM set/toggle ------------------------------------------------

    #[test]
    fn set_am_pm_sets_regardless_of_current_meridiem() {
        assert_eq!(set_am_pm((5, 30), true), (17, 30));
        assert_eq!(set_am_pm((17, 30), false), (5, 30));
    }

    #[test]
    fn set_am_pm_handles_the_12_hour_boundary() {
        // 12 AM (midnight) set to PM is 12 PM (noon), not 0 PM.
        assert_eq!(set_am_pm((0, 0), true), (12, 0));
        assert_eq!(set_am_pm((12, 0), false), (0, 0));
    }

    #[test]
    fn toggle_am_pm_flips_the_meridiem_keeping_the_display_hour() {
        assert_eq!(toggle_am_pm((0, 0)), (12, 0)); // 12 AM -> 12 PM
        assert_eq!(toggle_am_pm((12, 0)), (0, 0)); // 12 PM -> 12 AM
        assert_eq!(toggle_am_pm((5, 30)), (17, 30)); // 5 AM -> 5 PM
    }

    // -- step snapping/wrapping ------------------------------------------

    /// Steps `(h, m)` up (`+1`) or down (`-1`) and renders the result as `HH:MM`.
    fn stepped(h: u8, m: u8, step: u8, delta: i32) -> String {
        let (h, m) = step_time_of_day((h, m), step, delta);
        format!("{h:02}:{m:02}")
    }

    #[test]
    fn step_time_of_day_carries_the_minute_into_the_hour() {
        assert_eq!(stepped(19, 45, 15, 1), "20:00");
        assert_eq!(stepped(20, 0, 15, -1), "19:45");
        assert_eq!(stepped(19, 0, 15, 1), "19:15");
        assert_eq!(stepped(19, 30, 15, 1), "19:45");
    }

    #[test]
    fn step_time_of_day_wraps_around_midnight() {
        assert_eq!(stepped(0, 0, 15, -1), "23:45");
        assert_eq!(stepped(23, 45, 15, 1), "00:00");
        assert_eq!(stepped(23, 59, 15, 1), "00:00");
        assert_eq!(stepped(0, 5, 15, -1), "00:00");
    }

    #[test]
    fn step_time_of_day_moves_off_grid_values_to_the_next_grid_point() {
        assert_eq!(stepped(19, 37, 15, 1), "19:45");
        assert_eq!(stepped(19, 37, 15, -1), "19:30");
        assert_eq!(stepped(19, 59, 15, -1), "19:45");
        assert_eq!(stepped(19, 1, 15, 1), "19:15");
        assert_eq!(stepped(19, 1, 15, -1), "19:00");
    }

    #[test]
    fn step_time_of_day_honours_other_steps() {
        assert_eq!(stepped(19, 55, 5, 1), "20:00");
        assert_eq!(stepped(20, 0, 5, -1), "19:55");
        assert_eq!(stepped(19, 37, 5, 1), "19:40");
        assert_eq!(stepped(19, 37, 5, -1), "19:35");
        assert_eq!(stepped(19, 30, 30, 1), "20:00");
        assert_eq!(stepped(20, 0, 30, -1), "19:30");
        assert_eq!(stepped(19, 37, 30, 1), "20:00");
        assert_eq!(stepped(19, 37, 30, -1), "19:30");
        assert_eq!(stepped(23, 30, 30, 1), "00:00");
        assert_eq!(stepped(0, 0, 30, -1), "23:30");
        assert_eq!(stepped(10, 10, 1, 1), "10:11");
        assert_eq!(stepped(10, 0, 1, -1), "09:59");
    }

    #[test]
    fn step_time_of_day_wrap_lands_on_the_midnight_grid_when_step_does_not_divide_the_day() {
        // Step 25: grid points are 0, 25, … , 1425 (23:45) — 1440 is not a multiple.
        assert_eq!(stepped(23, 45, 25, 1), "00:00");
        assert_eq!(stepped(23, 50, 25, 1), "00:00");
        assert_eq!(stepped(0, 0, 25, -1), "23:45");
        assert_eq!(stepped(23, 45, 25, -1), "23:20");
        assert_eq!(stepped(0, 25, 25, -1), "00:00");
    }

    #[test]
    fn step_time_of_day_never_leaves_the_day() {
        for step in 1..=30u8 {
            for h in 0..24u8 {
                for m in 0..60u8 {
                    for delta in [1, -1] {
                        let (rh, rm) = step_time_of_day((h, m), step, delta);
                        assert!(rh < 24 && rm < 60, "{h}:{m} step {step} delta {delta}");
                        let total = rh as i32 * 60 + rm as i32;
                        assert_eq!(total % step as i32, 0, "{h}:{m} step {step} delta {delta}");
                    }
                }
            }
        }
    }

    #[test]
    fn step_value_minute_changes_the_meridiem_in_12h_display() {
        // 11:45 AM ↑ is 12:00 PM; 12:00 AM ↓ is 11:45 PM; 11:45 PM ↑ is 12:00 AM.
        assert_eq!(step_value(Segment::Minute, true, (11, 45), 15, 1), (12, 0));
        assert_eq!(step_value(Segment::Minute, true, (12, 0), 15, -1), (11, 45));
        assert_eq!(step_value(Segment::Minute, true, (0, 0), 15, -1), (23, 45));
        assert_eq!(step_value(Segment::Minute, true, (23, 45), 15, 1), (0, 0));
        assert_eq!(step_value(Segment::Minute, false, (19, 45), 15, 1), (20, 0));
    }

    #[test]
    fn step_value_hour_and_am_pm_leave_the_minutes_alone() {
        assert_eq!(step_value(Segment::Hour, false, (23, 45), 15, 1), (0, 45));
        assert_eq!(step_value(Segment::Hour, false, (0, 45), 15, -1), (23, 45));
        assert_eq!(step_value(Segment::AmPm, true, (11, 45), 15, 1), (23, 45));
    }

    #[test]
    fn stepped_segment_is_the_selected_one_or_the_minute_when_none() {
        let segs = segments_for(true);
        assert_eq!(stepped_segment(segs, None), Segment::Minute);
        assert_eq!(stepped_segment(segs, Some(0)), Segment::Hour);
        assert_eq!(stepped_segment(segs, Some(2)), Segment::AmPm);
        // No segment selected: the chevron steps the time of day with carry.
        let seg = stepped_segment(segs, None);
        assert_eq!(step_value(seg, true, (11, 45), 15, 1), (12, 0));
        assert_eq!(step_value(seg, false, (23, 45), 15, 1), (0, 0));
    }

    #[test]
    fn step_hour24_wraps_at_both_ends() {
        assert_eq!(step_hour24(23, 1), 0);
        assert_eq!(step_hour24(0, -1), 23);
    }

    #[test]
    fn step_hour12_wraps_without_a_zero() {
        assert_eq!(step_hour12(12, 1), 1);
        assert_eq!(step_hour12(1, -1), 12);
        assert_eq!(step_hour12(12, -1), 11);
    }

    #[test]
    fn step_value_hour12_preserves_the_meridiem() {
        // 12:59 PM stepping the hour up should stay PM (1:59 PM), never
        // cross back to AM.
        let (h, m) = step_value(Segment::Hour, true, (12, 59), 15, 1);
        assert_eq!((h, m), (13, 59));
    }

    #[test]
    fn step_value_am_pm_toggles_regardless_of_delta_sign() {
        assert_eq!(step_value(Segment::AmPm, true, (5, 0), 15, 1), (17, 0));
        assert_eq!(step_value(Segment::AmPm, true, (17, 0), 15, -1), (5, 0));
    }

    // -- segment display --------------------------------------------------

    #[test]
    fn segment_display_shows_placeholder_dashes_for_none() {
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let (text, placeholder) = segment_display(Segment::Hour, false, None, None, false, &labels);
        assert_eq!(text, "--");
        assert!(placeholder);
    }

    #[test]
    fn segment_display_shows_zero_padded_committed_values() {
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let (text, placeholder) =
            segment_display(Segment::Minute, false, Some((5, 7)), None, false, &labels);
        assert_eq!(text, "07");
        assert!(!placeholder);
    }

    #[test]
    fn segment_display_shows_the_provisional_digit_while_selected() {
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let (text, placeholder) =
            segment_display(Segment::Hour, false, Some((0, 0)), Some(1), true, &labels);
        assert_eq!(text, "1");
        assert!(!placeholder);
    }

    #[test]
    fn segment_display_am_pm_reflects_the_meridiem() {
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let (am_text, _) = segment_display(Segment::AmPm, true, Some((5, 0)), None, false, &labels);
        assert_eq!(am_text, "AM");
        let (pm_text, _) =
            segment_display(Segment::AmPm, true, Some((17, 0)), None, false, &labels);
        assert_eq!(pm_text, "PM");
    }

    #[test]
    fn segment_display_hour_has_no_leading_zero_in_12h_only() {
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let hour = |hour12, h| {
            segment_display(Segment::Hour, hour12, Some((h, 0)), None, false, &labels).0
        };
        assert_eq!(hour(true, 19), "7");
        assert_eq!(hour(true, 0), "12");
        assert_eq!(hour(true, 22), "10");
        assert_eq!(hour(false, 7), "07");
    }

    #[test]
    fn single_digit_parses_one_ascii_digit_only() {
        assert_eq!(single_digit("5"), Some(5));
        assert_eq!(single_digit("a"), None);
        assert_eq!(single_digit("12"), None);
        assert_eq!(single_digit(""), None);
    }

    #[test]
    fn time_field_builds_with_a_value_and_with_none() {
        let theme = HyprnuxTheme::new(true);
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        // font-scan-allow: this crate's own `time_field` primitive (it sets its own fonts), not iced's.
        let with_value: Element<'_, u32> = time_field(
            Some((19, 0)),
            false,
            15,
            &labels,
            |(h, m)| h as u32 * 100 + m as u32,
            &theme,
        );
        drop(with_value);
        let placeholder: Element<'_, u32> = time_field_disabled(None, true, &labels, &theme);
        drop(placeholder);
    }

    /// A disabled field takes exactly its enabled form's width in
    /// every style — the stepper keeps its (dimmed) chevron column.
    #[test]
    fn disabled_time_field_keeps_the_enabled_width() {
        let theme = HyprnuxTheme::new(true);
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        for style in [
            TimeFieldStyle::Inline,
            TimeFieldStyle::Stepper,
            TimeFieldStyle::Segmented,
        ] {
            for hour12 in [false, true] {
                let on_change: OnChange<'_, u32> = Rc::new(|(h, m)| h as u32 * 100 + m as u32);
                let enabled =
                    TimeField::new(None, hour12, 15, &labels, style, Some(on_change), &theme);
                let disabled =
                    TimeField::<u32>::new(None, hour12, 15, &labels, style, None, &theme);
                assert_eq!(
                    enabled.geometry.total_width, disabled.geometry.total_width,
                    "{style:?} hour12={hour12}"
                );
            }
        }
    }

    /// A `widget::Tree` re-`diff` (what a later `view()` rebuild does to
    /// reconcile a fresh widget instance against the persistent tree) must
    /// not reset this widget's selection, the way a tag mismatch forces
    /// `Tree::new` in place of `Widget::diff`. This builds a real `Tree` for one instance (`Tree::new`, exactly
    /// what `UserInterface::build` does), mutates its `TimeFieldState`
    /// directly (the same effect `TimeFieldSelect::custom` — and, in the
    /// running app, `operate()` — has, without needing a live `Renderer` to
    /// drive the full `Widget::operate`/`layout` path in a unit test), then
    /// re-diffs it against a **second**, freshly built instance — standing
    /// in for the next `view()` call's brand new `TimeField` at the same
    /// tree position — and confirms the selection is untouched. Since
    /// `TimeField::tag()` is unconditionally `TimeFieldState`'s own type
    /// tag (never varies with `style`/`hour12`/anything else), this is the
    /// only path `Tree::diff` ever takes for this widget — never the
    /// tag-mismatch/full-reset one — so this single case covers it.
    #[test]
    fn selection_persists_across_a_re_diff_widget_tree() {
        let theme = HyprnuxTheme::new(true);
        let labels = TimeLabels {
            am: "AM".to_string(),
            pm: "PM".to_string(),
        };
        let build = || -> Element<'static, ()> {
            time_field(Some((19, 0)), false, 15, &labels, |_| (), &theme)
        };

        let first = build();
        let mut tree = Tree::new(&first);
        {
            let state = tree.state.downcast_mut::<TimeFieldState>();
            state.hour12 = false;
            state.selected = Some(1);
            state.provisional = None;
        }
        assert_eq!(
            tree.state.downcast_ref::<TimeFieldState>().selected,
            Some(1)
        );

        // Stand in for a later `view()` call: a brand new widget instance,
        // reconciled against the *same* persistent tree.
        let second = build();
        second.as_widget().diff(&mut tree);

        assert_eq!(
            tree.state.downcast_ref::<TimeFieldState>().selected,
            Some(1),
            "a widget re-diff must never reset the segment selection"
        );
    }
}
