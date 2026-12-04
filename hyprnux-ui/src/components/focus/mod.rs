//! Keyboard focus — the crate-wide mechanism behind CONTRIBUTING.md's "Keyboard
//! reachable" rule (buttons/togglers/sliders/pick_lists have no `Focused` status, and
//! `Button`/`MouseArea` implement no focus operation at all in iced 0.14 —
//! `grep -rl "operation::Focusable"` in `iced_widget`'s source only turns
//! up `text_input`/`text_editor`/`combo_box`). It is the custom
//! focus-management layer those controls need, generalized from the
//! one-off precedent `primitives::stepped_slider` sets (its own module doc:
//! click-to-focus + a drawn `border_focus` ring + arrow-key handling, all
//! in real `widget::Tree` state) into a wrapper any element can use, not
//! just one hand-drawn canvas.
//!
//! Three pieces:
//! - [`focusable`]/[`Focusable`] — wraps an arbitrary child `Element` so it
//!   participates in [`iced::advanced::widget::operation::Focusable`] (Tab/
//!   Shift+Tab traversal, via iced's own `focus_next`/`focus_previous`
//!   operations), draws a keyboard-focus ring around the child, and turns
//!   `Enter`/`Space` into a caller-chosen "activate" message.
//! - [`navigation`] — the one-line `Subscription` an application wires up
//!   once to actually drive Tab/Shift+Tab (iced 0.14 has no built-in
//!   app-level Tab cycle; only the per-widget `Operation` primitives exist).
//! - [`focus_index`] — a deterministic "focus the Nth focusable" operation,
//!   the QA-flag building block (`--focus-index N` in the showcase) for a
//!   screenshot that needs a ring visible with no live keyboard input.
//!
//! [`Focusable`] goes past a single fixed activation message for three more
//! shapes, all opt-in (a plain [`focusable`] call is unaffected):
//! [`Focusable::on_key`] (crate-internal) consults a per-key handler for
//! anything `Enter`/`Space`/`Escape` don't already cover —
//! `primitives::slider`'s own ←/→/↑/↓/Home/End stepping, the one control
//! whose "activation" is a *range* of possible messages,
//! not one fixed `Message`; [`Focusable::activate_on_arrow_down`] treats a
//! trailing `ArrowDown` as an activation key too, the `<select>`/combobox
//! "Down opens the menu" convention; and [`Focusable::capture_activation`]/
//! [`focusable_trigger`] make a trigger focusable/ring-drawn and capture
//! that activation event *without* a `Message` to publish, for
//! `primitives::pick_list`'s trigger — see that function's own doc for why
//! (its real open state lives inside `components::Popover`'s hidden tree
//! state, which watches for the resulting capture instead). [`draw_ring`](wrapper::draw_ring)
//! is the ring-quad geometry itself, factored out so [`Focusable::
//! ring_around_child`] — `primitives::selection`'s `radio_group`/
//! `segmented_control`, a *group* of options where the ring must surround
//! whichever option is selected, not the group's own outer bounds — can
//! draw the identical ring around one indexed child instead of `content`'s
//! own outer bounds, without a second hand-rolled `Widget` that would
//! re-implement the whole of `Focusable`'s own `Widget` impl just for this
//! one difference — see [`Focusable::ring_around_child`]'s own doc.
//!
//! ## A capture-only activation swallows its own phantom `Escape`
//!
//! A hazard of [`focusable_trigger`]'s `capture_activation`
//! shape (`primitives::pick_list`'s trigger): iced 0.14 batches *every*
//! event queued since the last idle tick into one `events` slice handed to
//! one `UserInterface::update` call (`iced_winit-0.14.1/src/lib.rs`'s
//! `AboutToWait` arm collects `window_events` this way) — so a fast `Enter`
//! immediately followed by `Escape` (a quick typist, or synthetic key
//! dispatch, e.g. `ydotool`) can land in the *same* batch, before the
//! just-opened `Popover`'s own overlay exists yet to intercept anything
//! (`Popover::overlay` only returns `Some` once its hidden `State` is
//! already `Open` — which the `Enter` in this very batch is what sets).
//! Both events then reach the *base* widget tree — this trigger's own
//! `Focusable` included — in the same pass: `Enter` opens the popover (via
//! this widget's own `capture_activation`), then `Escape`, reaching the
//! very same still-focused `Focusable::update`, matched `KeyOutcome::Blur`
//! and reset `FocusState` right back out from under the panel it had just
//! told `Popover` to open — contradicting `popover.rs`'s documented
//! guarantee ("closing never had to move focus anywhere") and the showcase
//! caption "Escape returns focus to the trigger".
//!
//! [`FocusState::suppress_next_escape`] is the guard: a `capture_activation`
//! trigger arms it for exactly the next keyboard event after its own
//! activation, and a `Blur`-mapped `Escape` while armed is swallowed
//! (captured, `FocusState` left untouched) instead of blurring —
//! `decide_key_action` is the pure, unit-tested decision table this rests
//! on. A plain button/toggle/slider never arms it (only a genuine
//! `capture_activation` trigger does), so "Escape blurs an ordinary focused
//! control" is unaffected. The same decision table closes a second, related
//! gap: `Blur`/`Activate` check `shell.is_event_captured()` first, exactly
//! like the `Ignore` arm — `content`'s own `update()` (called first, on the
//! very same `Shell`) capturing a key for its own reasons must not be
//! followed by this widget's *own* Blur/Activate logic running right on top
//! of it, so that case is a no-op.
//!
//! ## Focus-visible: a click never shows the ring
//!
//! macOS's own rule, and the one this module follows: a mouse click still
//! *focuses* the control (so a following Tab/Shift+Tab continues from it in
//! the right layout order — iced's `focus_next`/`focus_previous` step off
//! of whichever widget's `operation::Focusable::is_focused` currently
//! answers `true`, and there is only one focus bit per widget to ask), but
//! never draws the ring; only a focus reached *through* `focus_next`/
//! `focus_previous` (i.e. the keyboard) does. This is why `FocusState`
//! (this module's private per-widget tree state, `primitives::
//! stepped_slider`'s own `SteppedSliderState` generalized) carries two
//! bits, not one — see its own doc — rather than reusing `is_focused` for
//! both jobs.

use iced::advanced::widget::operation::Focusable as FocusOperation;
use iced::advanced::widget::{self, Operation, Tree, Widget};
use iced::advanced::{layout, mouse, overlay, renderer, Clipboard, Layout, Shell};
use iced::keyboard::{self, key};
use iced::touch;
use iced::widget::{container, row, text};
use iced::{Background, Border, Color, Element, Event, Length, Rectangle, Shadow, Size, Vector};

use crate::theme::HyprnuxTheme;

mod operations;
mod scroll;
mod tab_trap;
#[cfg(test)]
mod tests;
mod wrapper;

pub use operations::{focus_index, navigation, FocusDirection};
pub use scroll::{focus_into_view, scroll_to_show, SCROLL_TO_SHOW_RELAUNCHES};
pub use wrapper::{focusable, Focusable};

pub(crate) use operations::{
    cycle_focus, FindFocusSlot, FocusFirst, FocusFirstTextEntry, FocusIndex, FocusProbe, FocusSlot,
    HideFocusables, TextEntry, UnfocusAll,
};
#[cfg(test)]
pub(crate) use scroll::{offset_to_show, Span};
pub(crate) use scroll::{scroll_to_focus, ScrollToShow, Scrollables};
pub(crate) use tab_trap::trap_tab;
pub(crate) use wrapper::{focusable_trigger, FocusState};

use scroll::scroll_focus_into_view;

/// Renders a keyboard shortcut display like `Ctrl + S` with styled key caps.
/// Each element in `keys` is a single key label (e.g. "Ctrl", "Shift", "S").
pub fn keyboard_shortcut<'a, Message: 'a>(
    keys: &[&str],
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let border_color = theme.colors().border_emphasis;
    let bg_color = if theme.is_dark() {
        crate::tokens::keycap::FILL_DARK
    } else {
        crate::tokens::keycap::FILL_LIGHT
    };
    let radius = theme.radii().small;
    let text_color = theme.colors().text_secondary;
    let separator_color = theme.colors().text_disabled;
    let font_size = theme.typography().label;
    let pad_h = theme.spacing().xs;
    let pad_v = theme.spacing().xxs;

    let mut shortcut_row = row![]
        .spacing(theme.spacing().xxs)
        .align_y(iced::Alignment::Center);

    for (i, key) in keys.iter().enumerate() {
        if i > 0 {
            shortcut_row = shortcut_row.push(
                text("+")
                    .font(theme.fonts().small)
                    .size(font_size)
                    .style(theme.text_style(separator_color)),
            );
        }

        shortcut_row = shortcut_row.push(
            container(
                text(key.to_string())
                    .font(theme.fonts().small)
                    .size(font_size)
                    .style(theme.text_style(text_color)),
            )
            .padding([pad_v, pad_h])
            .style(move |_: &iced::Theme| container::Style {
                background: Some(Background::Color(bg_color)),
                border: Border {
                    color: border_color,
                    width: 1.0,
                    radius: radius.into(),
                },
                ..Default::default()
            }),
        );
    }

    shortcut_row.into()
}
