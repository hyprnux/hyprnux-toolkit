//! `stepped_slider` — a slider whose thumb only ever rests on a caller-given
//! list of stop values (not necessarily evenly spaced, e.g. the Fonts
//! page's `[0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0]` text-scale ladder),
//! with a tick per stop and an optional caption centered under each one.
//!
//! `iced_widget::slider` (wrapped, unmodified, by [`super::slider`]) can't
//! do any of this: its `step` is a single fixed increment over a
//! `RangeInclusive<T>`, so arbitrary, unevenly-spaced stops aren't
//! representable at all; it has no notion of a tick or a per-position
//! caption; and (`iced::widget::slider::Status`
//! has no `Focused` variant, only `text_input`/`text_editor` implement the
//! focus operation in this iced version) it has no persistent keyboard
//! focus of its own — `Event::Keyboard` is only handled while the pointer
//! happens to be hovering it, and only `ArrowUp`/`ArrowDown`, never
//! `ArrowLeft`/`ArrowRight`/`Home`/`End` (verified against
//! `iced_widget-0.14.2/src/slider.rs`).
//!
//! This is a `canvas::Program`, not a raw `Widget` impl (the same choice
//! `primitives::pick_list`'s `TriggerProgram` and `components::menu_button`
//! made — see `TriggerProgram`'s own doc): `Canvas::update` forwards
//! *every* event to the program regardless of where the cursor is
//! (`iced_widget-0.14.2/src/canvas.rs`'s `Widget::update` just calls
//! `self.program.update(state, event, bounds, cursor)` unconditionally),
//! which is exactly what a focus-independent-of-hover *dragging* gesture
//! needs (the drag/hover half stays a hand-rolled `Program`, unlike the
//! keyboard-focus half below). Its `State` (`SteppedSliderState`) is real
//! `widget::Tree` state (via `Canvas`'s own `tree::Tag`/`tree::State`
//! plumbing), giving this control persistent per-instance `dragging`/
//! `hovered` flags across frames.
//!
//! **Tab traversal and the ring.** A bare
//! `canvas::Program` has no way to register itself with iced's
//! `operation::Focusable` — `Canvas`'s own `Widget::operate` doesn't expose
//! that hook to a `Program` at all — so [`stepped_slider`] wraps its
//! `Canvas` in `components::focus::Focusable`, exactly like
//! `primitives::slider`: the wrapper owns Tab/Shift+Tab traversal, the
//! macOS focus-visible ring rule, and a per-key handler
//! (`Focusable::on_key`) for this control's own ←/→/↑/↓ (one stop,
//! clamped, unlike `radio_group`'s wrap-around — see [`step_index`]) and
//! `Home`/`End` (jump to the first/last stop). Mouse click-to-focus is
//! `Focusable`'s own generic press/click-elsewhere handling (the same
//! mechanism every other focusable primitive in this crate uses), not a
//! bespoke one on this canvas — `SteppedSliderState` has no `focused` bit,
//! only `dragging`/`hovered` (drag gestures and hover-driven knob-border
//! color never depend on being "focused", only on a press/cursor actually
//! landing on the canvas's own bounds). The ring itself is drawn by
//! `Focusable` too — a rounded-rect around the whole control's bounds,
//! `components::focus::draw_ring`'s exact geometry, the same look every
//! other focusable control in this crate shares — not by this canvas.
//!
//! Look: reuses `HyprnuxTheme::slider_style()`'s real `iced::widget::
//! slider::Style` (rail colors/width, handle shape/color/border) at each
//! of its three `Status` variants, extracted once at construction time (see
//! [`stepped_slider`]'s doc for why — `canvas::Program::draw`'s own
//! `theme: &Theme` parameter is the *generic* `iced::Theme`, never this
//! crate's `HyprnuxTheme`, the same constraint `TriggerProgram::draw`
//! documents), so both sliders render with the same rail/knob regardless of
//! which one a given page uses.

use iced::advanced::text::Alignment as TextAlignment;
use iced::alignment::Vertical;
use iced::keyboard::key;
use iced::touch;
use iced::widget::canvas::{self, Geometry, Stroke, Text as CanvasText};
use iced::widget::Canvas;
use iced::{
    border, mouse, Background, Color, Element, Event, Font, Length, Point, Rectangle, Size, Theme,
};

use crate::components::focus::Focusable;
use crate::internal::state_cache::StateCache;
use crate::theme::{HyprnuxTheme, SurfaceLevel};

/// Nearest stop index for a (possibly off-stop) `value` — an off-stop
/// stored value puts the thumb on the nearest stop while the caller's own
/// readout keeps showing the real value. Ties break toward the
/// lower index (a strict `<` comparison keeps the first minimum found).
/// Panics in debug builds if `stops` is empty — every caller of
/// [`stepped_slider`] must supply at least one stop.
pub(crate) fn nearest_index(stops: &[f64], value: f64) -> usize {
    debug_assert!(!stops.is_empty(), "stepped_slider: stops must not be empty");
    let mut best = 0usize;
    let mut best_distance = f64::INFINITY;
    for (index, &stop) in stops.iter().enumerate() {
        let distance = (stop - value).abs();
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best
}

/// `stops[index]`, clamped to the last stop if `index` is out of range
/// (defensive only — every caller here already clamps its own indices).
pub(crate) fn value_at(stops: &[f64], index: usize) -> f64 {
    stops
        .get(index)
        .copied()
        .unwrap_or_else(|| stops[stops.len() - 1])
}

/// Maps a horizontal ratio (`0.0` at the track's left edge, `1.0` at its
/// right edge) to the nearest stop index. The thumb moves over stop
/// *indices*, spaced evenly, never over the stop values themselves — so a
/// drag position maps to `stops.len()` even divisions first, and only
/// then to a value via [`value_at`].
pub(crate) fn index_at_ratio(len: usize, ratio: f32) -> usize {
    if len <= 1 {
        return 0;
    }
    let clamped = ratio.clamp(0.0, 1.0);
    (clamped * (len - 1) as f32).round() as usize
}

/// One keyboard step (`delta` = `1` or `-1`) from `current`, clamped to
/// `0..len-1`. `Home`/`End` bypass this and jump to `0`/`len - 1` directly.
pub(crate) fn step_index(current: usize, delta: i32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let max = (len - 1) as i64;
    (current as i64 + delta as i64).clamp(0, max) as usize
}

/// Horizontal alignment for the caption under stop `index` (of `len`
/// total): the first and last ticks sit exactly at the track's own
/// left/right edges (see [`SteppedSliderProgram::x_for_index`]), so a
/// caption centered under either one would spill half its own width
/// outside the widget's bounds (« Plus petit » would read as « petit »,
/// « Très grand » as « Très g »). The first caption instead aligns its
/// **left** edge to its tick, the last aligns its **right** edge to its
/// tick, so both grow only *inward*, away from the edge they'd otherwise
/// spill past; every caption in between is centered. A single stop (`len <= 1`, no caller
/// today has this) stays centered — there's no "other end" to spill past.
pub(crate) fn caption_alignment(len: usize, index: usize) -> TextAlignment {
    if len <= 1 {
        TextAlignment::Center
    } else if index == 0 {
        TextAlignment::Left
    } else if index == len - 1 {
        TextAlignment::Right
    } else {
        TextAlignment::Center
    }
}

/// Extracts the solid `Color` out of a `Background` — every color this
/// crate's `slider_style()` produces is `Color::into()` (a plain solid
/// fill; grep confirms no `Background::Gradient` anywhere in
/// `HyprnuxTheme::slider_style`), so the gradient arm is unreachable in
/// practice and only exists to keep this total.
fn solid_color(background: Background) -> Color {
    match background {
        Background::Color(color) => color,
        Background::Gradient(iced::Gradient::Linear(linear)) => linear
            .stops
            .into_iter()
            .flatten()
            .next()
            .map(|stop| stop.color)
            .unwrap_or(Color::WHITE),
    }
}

/// Per-instance state this control needs across frames — the drag
/// tracking `iced::widget::slider` can't offer (see the module doc).
/// Lives in the real `widget::Tree` (via `Canvas`'s own state plumbing),
/// not in the caller's application state: nothing about *which stop is
/// being dragged* is meaningful to a caller, only the committed value
/// ([`stepped_slider`]'s `on_change`/`on_release`) is. Keyboard focus
/// itself lives one level up, in the `components::focus::Focusable`
/// wrapper's own `FocusState` — not duplicated here.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct SteppedSliderState {
    /// Set on press, cleared on release — gates whether `CursorMoved`
    /// updates the value and whether a release fires `on_release`.
    dragging: bool,
    /// Hover only drives which of `slider_style()`'s three `Status`
    /// variants the knob border renders at cosmetically; it plays no part
    /// in focus or dragging.
    hovered: bool,
}

/// The `canvas::Program` behind [`stepped_slider`] — see the module doc
/// for why this is a `canvas::Program` rather than a raw `Widget` impl,
/// and why every color/geometry field here is captured from
/// `HyprnuxTheme` at construction time instead of read from `draw`'s own
/// `theme: &Theme` parameter.
struct SteppedSliderProgram<'a, Message> {
    stops: &'a [f64],
    /// Caption per stop, blank strings allowed. Shorter than `stops` is
    /// tolerated (missing entries read as blank) rather than panicking — a
    /// caller mid-edit of a manifest shouldn't crash the whole page over a
    /// length mismatch.
    labels: &'a [&'a str],
    value: f64,
    on_change: Box<dyn Fn(f64) -> Message + 'a>,
    /// Fired (cloned, like `iced_widget::slider::Slider::on_release`'s own
    /// `Option<Message>` — the same "no value on the message itself"
    /// shape, since a caller wanting the released value already has it
    /// from the last `on_change`) when a drag ends. A keyboard step's
    /// release is published one level up, by the `Focusable` wrapper
    /// (`on_key_release`).
    on_release: Option<Message>,

    // -- Style, captured from `HyprnuxTheme::slider_style()` + this
    // crate's own tokens at construction (see struct doc). --
    rail_fill: Color,
    rail_bg: Color,
    rail_width: f32,
    handle_color: Color,
    handle_radius: f32,
    handle_border_idle: Color,
    handle_border_hover: Color,
    handle_border_dragged: Color,
    tick_color: Color,
    caption_color: Color,
    caption_font: Font,
    caption_size: f32,
    /// Height of the interactive track/knob row — `theme.sizing()
    /// .control_height`, which already grows with `textScale`
    /// (`Sizing::grown_for_text`), so this control's geometry grows with
    /// text size the same way every other control's does, with no
    /// formula of its own to keep in sync.
    control_height: f32,
    caption_gap: f32,
    caption_line_height: f32,

    cache: StateCache<SteppedSliderState>,
}

impl<'a, Message> SteppedSliderProgram<'a, Message> {
    /// x position (local frame, `0` at the track's left edge) of stop
    /// `index`, for a track `width` px wide — the same even-by-index
    /// spacing [`index_at_ratio`] inverts.
    fn x_for_index(len: usize, index: usize, width: f32) -> f32 {
        if len <= 1 {
            width / 2.0
        } else {
            (index as f32 / (len - 1) as f32) * width
        }
    }

    /// Tick radius — a small dot, a quarter of the knob's own radius.
    fn tick_radius(&self) -> f32 {
        (self.handle_radius * 0.25).max(1.5)
    }
}

impl<'a, Message: Clone> canvas::Program<Message> for SteppedSliderProgram<'a, Message> {
    type State = SteppedSliderState;

    fn update(
        &self,
        state: &mut SteppedSliderState,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let len = self.stops.len();
        if len == 0 {
            return None;
        }

        let index_at_cursor = |position: Point| -> usize {
            let ratio = (position.x - bounds.x) / bounds.width.max(1.0);
            index_at_ratio(len, ratio)
        };
        let publish_if_changed = |index: usize| -> Option<canvas::Action<Message>> {
            let new_value = value_at(self.stops, index);
            if (new_value - self.value).abs() > f64::EPSILON {
                Some(canvas::Action::publish((self.on_change)(new_value)).and_capture())
            } else {
                Some(canvas::Action::request_redraw().and_capture())
            }
        };

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(position) = cursor.position_over(bounds) {
                    state.dragging = true;
                    publish_if_changed(index_at_cursor(position))
                } else {
                    None
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. }) => {
                let hovered = cursor.is_over(bounds);
                if state.dragging {
                    let moved = cursor
                        .land()
                        .position()
                        .map(index_at_cursor)
                        .and_then(publish_if_changed);
                    if state.hovered != hovered {
                        state.hovered = hovered;
                    }
                    moved
                } else if state.hovered != hovered {
                    state.hovered = hovered;
                    Some(canvas::Action::request_redraw())
                } else {
                    None
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
                if state.dragging {
                    state.dragging = false;
                    match self.on_release.clone() {
                        Some(message) => Some(canvas::Action::publish(message)),
                        None => Some(canvas::Action::request_redraw()),
                    }
                } else {
                    None
                }
            }
            // Keyboard steps (arrows/Home/End) are handled one level up, by
            // `stepped_slider`'s own `components::focus::Focusable::on_key`
            // — see the module doc's "Tab traversal and the ring" section.
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &SteppedSliderState,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // `hovered`/`dragging` change without a view rebuild, so the cache
        // is keyed on `state` (see `StateCache`).
        let geometry = self.cache.draw(renderer, bounds.size(), state, |frame| {
            let len = self.stops.len();
            if len == 0 {
                return;
            }

            let width = bounds.width;
            let track_y = self.control_height / 2.0;
            let index = nearest_index(self.stops, self.value);
            let knob_x = Self::x_for_index(len, index, width);

            // Rail — unfilled background across the full width, then the
            // accent fill drawn on top from the left edge to the knob
            // (sharp right edge; the knob covers the seam — the same
            // "canvas draws a simplified approximation, the knob hides the
            // seam" trade-off `TriggerProgram`'s own frame drawing makes).
            frame.fill(
                &canvas::Path::rounded_rectangle(
                    Point::new(0.0, track_y - self.rail_width / 2.0),
                    Size::new(width, self.rail_width),
                    border::radius(self.rail_width / 2.0),
                ),
                self.rail_bg,
            );
            if knob_x > 0.0 {
                frame.fill(
                    &canvas::Path::rectangle(
                        Point::new(0.0, track_y - self.rail_width / 2.0),
                        Size::new(knob_x, self.rail_width),
                    ),
                    self.rail_fill,
                );
            }

            // Ticks — one per stop, drawn under the knob so the active
            // stop's own tick simply disappears beneath it.
            for i in 0..len {
                let x = Self::x_for_index(len, i, width);
                frame.fill(
                    &canvas::Path::circle(Point::new(x, track_y), self.tick_radius()),
                    self.tick_color,
                );
            }

            // The keyboard-focus ring is drawn by the outer
            // `components::focus::Focusable` wrapper (see the module doc),
            // not by this canvas.

            // Knob
            let handle_border = if state.dragging {
                self.handle_border_dragged
            } else if state.hovered {
                self.handle_border_hover
            } else {
                self.handle_border_idle
            };
            frame.fill(
                &canvas::Path::circle(Point::new(knob_x, track_y), self.handle_radius),
                self.handle_color,
            );
            frame.stroke(
                &canvas::Path::circle(Point::new(knob_x, track_y), self.handle_radius),
                Stroke::default().with_color(handle_border).with_width(1.0),
            );

            // Captions — centered under each tick; a blank string simply
            // draws nothing.
            if !self.labels.is_empty() {
                let caption_y =
                    self.control_height + self.caption_gap + self.caption_line_height / 2.0;
                for i in 0..len {
                    let label = self.labels.get(i).copied().unwrap_or("");
                    if label.is_empty() {
                        continue;
                    }
                    let x = Self::x_for_index(len, i, width);
                    frame.fill_text(CanvasText {
                        content: label.to_string(),
                        position: Point::new(x, caption_y),
                        size: self.caption_size.into(),
                        color: self.caption_color,
                        font: self.caption_font,
                        align_x: caption_alignment(len, i),
                        align_y: Vertical::Center,
                        ..CanvasText::default()
                    });
                }
            }
        });

        vec![geometry]
    }

    fn mouse_interaction(
        &self,
        state: &SteppedSliderState,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

/// A slider whose thumb only ever rests on `stops` — see the module doc.
///
/// `stops` are f64 values in the caller's own unit (need not be evenly
/// spaced, sorted ascending is assumed but not enforced — an unsorted list
/// just makes [`nearest_index`]'s "closest by value" search and the
/// index-ordered tick layout disagree visually, which is a caller bug, not
/// one this function guards against). `value` need not be one of `stops`:
/// the thumb renders on the nearest one, while the caller's own readout
/// beside this control keeps showing the real `value`.
///
/// `labels`, aligned with `stops` by index, are captions centered under
/// each tick; pass `&[]` for no captions at all, or an entry of `""` to
/// leave one specific tick blank (e.g. every stop but the first/default/
/// last — see the Fonts showcase page). Every entry is drawn through
/// `theme.fonts().small`, so a caller's translated strings (this crate
/// draws no text of its own to translate) still pass the crate-wide
/// explicit-font rule (`tests/font_scan_guard.rs`).
///
/// `on_change` fires with the exact stop value on every commit: a drag
/// step, a keyboard step (←/→/↑/↓ move one stop, clamped — `Home`/`End`
/// jump to the first/last, see [`step_index`]), or a click landing on a new
/// stop. `on_release`, cloned like `iced_widget::slider::Slider::
/// on_release`'s own `Option<Message>`, fires once a mouse/touch drag ends,
/// and once a keyboard step's key comes back up (a key press is a
/// press-to-release gesture too, see `Focusable::on_key_release`), so a
/// `commitOn: release`-style caller commits keyboard steps like drags.
///
/// Grows with text scale the same way every other control does — see
/// [`SteppedSliderProgram::control_height`]'s doc.
pub fn stepped_slider<'a, Message: Clone + 'a>(
    stops: &'a [f64],
    value: f64,
    labels: &'a [&'a str],
    on_change: impl Fn(f64) -> Message + 'a,
    on_release: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    debug_assert!(!stops.is_empty(), "stepped_slider: stops must not be empty");
    let on_change = std::rc::Rc::new(on_change);

    // Reuse `theme.slider_style()`'s real `Style` at each status — see the
    // module doc. The closure ignores its own `&Theme` argument (see
    // `HyprnuxTheme::slider_style`'s `move |_theme: &Theme, status| { .. }`),
    // so any `Theme` value here is a placeholder never actually read.
    let style_fn = theme.slider_style();
    let placeholder_theme = Theme::Light;
    let active = style_fn(&placeholder_theme, iced::widget::slider::Status::Active);
    let hovered = style_fn(&placeholder_theme, iced::widget::slider::Status::Hovered);
    let dragged = style_fn(&placeholder_theme, iced::widget::slider::Status::Dragged);

    let handle_radius = match active.handle.shape {
        iced::widget::slider::HandleShape::Circle { radius } => radius,
        iced::widget::slider::HandleShape::Rectangle { width, .. } => f32::from(width) / 2.0,
    };

    let colors = theme.colors();
    let caption_size = theme.typography().caption;
    let caption_gap = theme.spacing().xs;
    let caption_line_height = caption_size * 1.4;
    let control_height = theme.sizing().control_height;
    let has_captions = !labels.is_empty();
    let total_height = control_height
        + if has_captions {
            caption_gap + caption_line_height
        } else {
            0.0
        };

    let program = SteppedSliderProgram {
        stops,
        labels,
        value,
        on_change: {
            let on_change = on_change.clone();
            Box::new(move |v| on_change(v))
        },
        on_release: on_release.clone(),
        rail_fill: solid_color(active.rail.backgrounds.0),
        rail_bg: solid_color(active.rail.backgrounds.1),
        rail_width: active.rail.width,
        handle_color: solid_color(active.handle.background),
        handle_radius,
        handle_border_idle: active.handle.border_color,
        handle_border_hover: hovered.handle.border_color,
        handle_border_dragged: dragged.handle.border_color,
        tick_color: colors.border_subtle,
        caption_color: colors.text_secondary,
        caption_font: theme.fonts().small,
        caption_size,
        control_height,
        caption_gap,
        caption_line_height,
        cache: StateCache::default(),
    };

    let canvas = Canvas::new(program)
        .width(Length::Fill)
        .height(Length::Fixed(total_height));

    // Tab traversal + the shared ring — see the module doc's
    // "Tab traversal and the ring" section for why this can't live inside
    // the canvas `Program` itself.
    let ring_radius = theme.radii_for(SurfaceLevel::Regular);
    Focusable::new(canvas, ring_radius, theme)
        .on_key(move |key| {
            let current = nearest_index(stops, value);
            let target = match key {
                key::Key::Named(key::Named::ArrowRight | key::Named::ArrowUp) => {
                    Some(step_index(current, 1, stops.len()))
                }
                key::Key::Named(key::Named::ArrowLeft | key::Named::ArrowDown) => {
                    Some(step_index(current, -1, stops.len()))
                }
                key::Key::Named(key::Named::Home) => Some(0),
                key::Key::Named(key::Named::End) => Some(stops.len() - 1),
                _ => None,
            };
            target.map(|index| on_change(value_at(stops, index)))
        })
        .on_key_release(on_release)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STOPS: [f64; 7] = [0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

    #[test]
    fn nearest_index_finds_exact_stops() {
        for (i, &stop) in STOPS.iter().enumerate() {
            assert_eq!(nearest_index(&STOPS, stop), i);
        }
    }

    #[test]
    fn nearest_index_snaps_off_stop_values_to_the_closest_stop() {
        // Between 1.0 and 1.1, closer to 1.0.
        assert_eq!(nearest_index(&STOPS, 1.02), 1);
        // Between 1.1 and 1.25, closer to 1.25.
        assert_eq!(nearest_index(&STOPS, 1.2), 3);
        // Below the first stop clamps to it.
        assert_eq!(nearest_index(&STOPS, 0.1), 0);
        // Above the last stop clamps to it.
        assert_eq!(nearest_index(&STOPS, 9.0), 6);
    }

    #[test]
    fn value_at_reads_back_the_exact_stop() {
        for (i, &stop) in STOPS.iter().enumerate() {
            assert_eq!(value_at(&STOPS, i), stop);
        }
    }

    #[test]
    fn value_at_out_of_range_clamps_to_the_last_stop() {
        assert_eq!(value_at(&STOPS, 999), STOPS[STOPS.len() - 1]);
    }

    #[test]
    fn index_at_ratio_spaces_stops_evenly_by_index_not_by_value() {
        // 7 stops -> 6 even divisions, regardless of the stops' own
        // (unevenly spaced) values.
        assert_eq!(index_at_ratio(STOPS.len(), 0.0), 0);
        assert_eq!(index_at_ratio(STOPS.len(), 1.0), 6);
        assert_eq!(index_at_ratio(STOPS.len(), 0.5), 3);
        // A ratio a hair past the 2/6 boundary rounds up to index 2.
        assert_eq!(index_at_ratio(STOPS.len(), 2.0 / 6.0 + 0.01), 2);
    }

    #[test]
    fn index_at_ratio_clamps_out_of_range_ratios() {
        assert_eq!(index_at_ratio(STOPS.len(), -1.0), 0);
        assert_eq!(index_at_ratio(STOPS.len(), 2.0), 6);
    }

    #[test]
    fn index_at_ratio_single_stop_is_always_zero() {
        assert_eq!(index_at_ratio(1, 0.0), 0);
        assert_eq!(index_at_ratio(1, 1.0), 0);
    }

    #[test]
    fn caption_alignment_attaches_the_first_and_last_captions_to_their_tick() {
        // 7 stops: index 0 is the first tick (at the track's left edge),
        // index 6 the last (at the track's right edge) — see `STOPS`.
        assert_eq!(caption_alignment(STOPS.len(), 0), TextAlignment::Left);
        assert_eq!(caption_alignment(STOPS.len(), 6), TextAlignment::Right);
    }

    #[test]
    fn caption_alignment_centers_every_middle_caption() {
        for i in 1..STOPS.len() - 1 {
            assert_eq!(caption_alignment(STOPS.len(), i), TextAlignment::Center);
        }
    }

    #[test]
    fn caption_alignment_centers_a_single_stop() {
        assert_eq!(caption_alignment(1, 0), TextAlignment::Center);
    }

    #[test]
    fn step_index_moves_by_one_and_clamps_at_both_ends() {
        assert_eq!(step_index(3, 1, STOPS.len()), 4);
        assert_eq!(step_index(3, -1, STOPS.len()), 2);
        assert_eq!(step_index(0, -1, STOPS.len()), 0);
        assert_eq!(step_index(6, 1, STOPS.len()), 6);
    }

    #[test]
    fn solid_color_reads_through_a_plain_color_background() {
        let c = Color::from_rgb(0.1, 0.2, 0.3);
        assert_eq!(solid_color(Background::Color(c)), c);
    }

    #[test]
    fn stepped_slider_builds_at_an_off_stop_value() {
        let theme = HyprnuxTheme::new(true);
        let labels: [&str; 7] = ["Plus petit", "Par défaut", "", "", "", "", "Très grand"];
        // font-scan-allow: this crate's own `stepped_slider` primitive (it sets its own font), not iced's.
        let element: Element<'_, f64> =
            stepped_slider(&STOPS, 1.1_f64, &labels, |v| v, None, &theme);
        drop(element);
    }
}
