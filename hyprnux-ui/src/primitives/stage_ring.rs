//! A ring cut into one segment per stage, around a centre glyph: the
//! progress of something that happens step by step (a fingerprint
//! enrollment: the reader asks for N touches).
//!
//! ```ignore
//! primitives::stage_ring(4, Some(8), &theme)
//!     .tone(StageTone::Active)
//!     .center(icon_colored(IconName::Fingerprint, 40.0, ..))
//! ```
//!
//! Segments start at the top and run clockwise, one per stage, a small gap
//! between two; past [`CONTINUOUS_ABOVE`] stages the gaps would be hair
//! lines, so the ring is one arc filled in proportion. A total that is
//! `None` (or `Some(0)`) is a ring of unknown extent: a 30 % arc turning
//! with the caller's `phase` ([`indeterminate_phase`](super::indicator::
//! indeterminate_phase), redrawn by `spinner_ticks()`), parked at the top
//! under `theme.reduce_motion()`: still "in progress", never moving.
//!
//! The widget keeps no state and starts no timer: the caller owns `phase`
//! and `pulse` (the progress, `0..1`, of the [`PULSE_DURATION`] pulse the
//! newest segment plays when a stage passes; `1.0`, the default, is none).
//! Under reduce motion the pulse is not drawn either.
//!
//! The ring tells a screen reader its state through `Operation::text`: a
//! `label` the caller passes (translated), or by default "Step 4 of 8",
//! "3 presses", "Done".

use std::f32::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::widget::canvas::{self, Cache, Geometry, Path, Stroke};
use iced::widget::{container, Canvas, Stack};
use iced::{Color, Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::theme::HyprnuxTheme;
use crate::tokens::colors::SemanticColors;

/// How long the newest segment's pulse lasts: the caller turns the time
/// since a stage passed into `pulse = elapsed / PULSE_DURATION`.
pub const PULSE_DURATION: Duration = Duration::from_millis(200);

/// The ring's size when `size` is not set.
const DEFAULT_SIZE: f32 = 96.0;
/// The smallest ring drawn.
const MIN_SIZE: f32 = 16.0;
/// The stroke below [`THICK_FROM`] px.
const STROKE: f32 = 4.0;
/// The stroke from [`THICK_FROM`] px.
const STROKE_THICK: f32 = 6.0;
const THICK_FROM: f32 = 96.0;
/// The gap between two segments, in degrees, from [`NARROW_BELOW`] px.
const GAP_DEGREES: f32 = 6.0;
/// The gap below [`NARROW_BELOW`] px, where 6 degrees would close up.
const GAP_NARROW_DEGREES: f32 = 3.0;
const NARROW_BELOW: f32 = 64.0;
/// More stages than this are one continuous arc.
pub const CONTINUOUS_ABOVE: u32 = 24;
/// The share of the ring an unknown extent's arc covers.
const INDETERMINATE_SHARE: f32 = 0.3;
/// The opacity the newest segment starts its pulse at.
pub(crate) const PULSE_FROM_ALPHA: f32 = 0.6;
/// How much wider the newest segment's stroke starts, in px.
const PULSE_GROW: f32 = 2.0;
/// Where a ring starts: the top, clockwise from there.
const TOP: f32 = -FRAC_PI_2;

/// What the ring says about the stage it is at: the colour of what is
/// filled. Drawn in the graphic-strength tones (`accent_graphic`,
/// `warning_strong`, `danger_strong`, `success_strong`): each reaches 3:1
/// (WCAG 1.4.11) on the opaque window surface, which plain `accent` (dark)
/// and `warning`/`success` (light) do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageTone {
    /// Going well: the accent.
    #[default]
    Active,
    /// A stage did not count, try again: the warning colour.
    Retry,
    /// It failed: the danger colour.
    Error,
    /// All stages passed: the success colour.
    Done,
}

impl StageTone {
    /// The colour of this tone in `theme`, for what the caller tints to
    /// match (the glyph in the ring's centre).
    pub fn color(self, theme: &HyprnuxTheme) -> Color {
        self.color_in(theme.colors())
    }

    pub(crate) fn color_in(self, colors: &SemanticColors) -> Color {
        match self {
            StageTone::Active => colors.accent_graphic,
            StageTone::Retry => colors.warning_strong,
            StageTone::Error => colors.danger_strong,
            StageTone::Done => colors.success_strong,
        }
    }
}

/// A ring of `done` stages passed out of `total` (`None` when the reader
/// does not say). See the module doc and the builder's methods.
pub fn stage_ring<'a, Message: 'a>(
    done: u32,
    total: Option<u32>,
    theme: &HyprnuxTheme,
) -> StageRing<'a, Message> {
    StageRing {
        done,
        total,
        tone: StageTone::Active,
        size: DEFAULT_SIZE,
        phase: 0.0,
        pulse: 1.0,
        label: None,
        center: None,
        colors: *theme.colors(),
        reduce_motion: theme.reduce_motion(),
    }
}

/// A [`stage_ring`] being built.
pub struct StageRing<'a, Message> {
    done: u32,
    total: Option<u32>,
    tone: StageTone,
    size: f32,
    phase: f32,
    pulse: f32,
    label: Option<String>,
    center: Option<Element<'a, Message>>,
    colors: SemanticColors,
    reduce_motion: bool,
}

impl<'a, Message: 'a> StageRing<'a, Message> {
    /// The colour of what is filled: [`StageTone::Active`] by default.
    pub fn tone(mut self, tone: StageTone) -> Self {
        self.tone = tone;
        self
    }

    /// The ring's side in px: 96 by default. The stroke is 4 px, 6 px from
    /// 96.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Where the arc of an unknown extent is, `0.0..1.0` and wrapping:
    /// `indeterminate_phase(elapsed)`. Ignored when the total is known.
    pub fn phase(mut self, phase: f32) -> Self {
        self.phase = phase;
        self
    }

    /// The progress, `0.0..1.0`, of the [`PULSE_DURATION`] pulse of the
    /// segment that was filled last; `1.0` (the default) draws none, and
    /// reduce motion draws none whatever it says. A continuous arc (more
    /// than [`CONTINUOUS_ABOVE`] stages) has no pulse: its newest slice is
    /// too thin to see one.
    pub fn pulse(mut self, pulse: f32) -> Self {
        self.pulse = pulse;
        self
    }

    /// What a screen reader says, translated by the caller. The default is
    /// English: "Step 4 of 8", "3 presses" without a total, "Done".
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What sits in the ring's centre (a glyph, a count), centred in the
    /// ring's square.
    pub fn center(mut self, center: impl Into<Element<'a, Message>>) -> Self {
        self.center = Some(center.into());
        self
    }
}

impl<'a, Message: 'a> From<StageRing<'a, Message>> for Element<'a, Message> {
    fn from(ring: StageRing<'a, Message>) -> Self {
        let size = if ring.size.is_finite() {
            ring.size.max(MIN_SIZE)
        } else {
            DEFAULT_SIZE
        };
        let spinning = is_indeterminate(ring.total);
        let total = ring.total.unwrap_or(0);
        let program = StageRingProgram {
            spans: if spinning {
                Vec::new()
            } else {
                segment_spans(ring.done, total, size)
            },
            continuous: total > CONTINUOUS_ABOVE,
            spin: spinning.then(|| indeterminate_span(ring.phase, ring.reduce_motion)),
            pulsed: pulsed_segment(ring.done, ring.total).filter(|_| !ring.reduce_motion),
            pulse: if ring.reduce_motion {
                None
            } else {
                pulse_look(ring.pulse)
            },
            fill: ring.tone.color_in(&ring.colors),
            track: ring.colors.border_subtle,
            cache: Cache::default(),
        };
        let label = ring
            .label
            .unwrap_or_else(|| default_label(ring.done, ring.total, ring.tone));
        let side = Length::Fixed(size);
        let mut layers: Vec<Element<'a, Message>> =
            vec![Canvas::new(program).width(side).height(side).into()];
        if let Some(center) = ring.center {
            // `center_x`/`center_y` would set the width and height, which
            // would clobber the fixed size and break the stack's alignment;
            // `align_x`/`align_y` only center the content.
            layers.push(
                container(center)
                    .width(side)
                    .height(side)
                    .align_x(iced::Alignment::Center)
                    .align_y(iced::Alignment::Center)
                    .into(),
            );
        }
        Element::new(Spoken {
            content: Stack::with_children(layers).width(side).height(side).into(),
            label,
        })
    }
}

/// Whether the total says nothing: the ring turns instead of filling.
pub(crate) fn is_indeterminate(total: Option<u32>) -> bool {
    matches!(total, None | Some(0))
}

/// What a screen reader says by default, see [`StageRing::label`].
pub(crate) fn default_label(done: u32, total: Option<u32>, tone: StageTone) -> String {
    if tone == StageTone::Done {
        return "Done".to_string();
    }
    match total.filter(|total| *total > 0) {
        Some(total) => format!("Step {} of {total}", done.min(total)),
        None if done == 1 => "1 press".to_string(),
        None => format!("{done} presses"),
    }
}

/// How the newest piece looks `pulse` (`0.0..1.0`) of the way through the
/// pulse: its opacity (60 % up to 100 %) and how many px wider its stroke
/// is (2 down to 0). `None` once the pulse is over, or when `pulse` is not
/// a number: nothing to draw differently.
pub(crate) fn pulse_look(pulse: f32) -> Option<(f32, f32)> {
    if !pulse.is_finite() || pulse >= 1.0 {
        return None;
    }
    let pulse = pulse.max(0.0);
    Some((
        PULSE_FROM_ALPHA + (1.0 - PULSE_FROM_ALPHA) * pulse,
        PULSE_GROW * (1.0 - pulse),
    ))
}

/// The stroke of a ring `size` px wide.
fn stroke_width(size: f32) -> f32 {
    if size >= THICK_FROM {
        STROKE_THICK
    } else {
        STROKE
    }
}

/// The gap between two segments of a ring `size` px wide, in radians.
fn gap_radians(size: f32) -> f32 {
    let degrees = if size < NARROW_BELOW {
        GAP_NARROW_DEGREES
    } else {
        GAP_DEGREES
    };
    degrees.to_radians()
}

/// One arc of the ring: where it starts (radians, clockwise from the
/// positive x axis), how far it sweeps, and whether it is filled.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    start: f32,
    sweep: f32,
    filled: bool,
}

/// The arcs of a ring `size` px wide with `done` of `total` stages
/// passed (`done` cut to `total`; a `total` of 0 counts as 1).
///
/// Up to [`CONTINUOUS_ABOVE`] stages: one arc per stage, in order from the
/// top, with the gap between two. More: no gaps, a single arc from the top
/// as long as the share passed (the track under it is the caller's).
fn segment_spans(done: u32, total: u32, size: f32) -> Vec<Segment> {
    let total = total.max(1);
    let done = done.min(total);
    if total > CONTINUOUS_ABOVE {
        return vec![Segment {
            start: TOP,
            sweep: TAU * done as f32 / total as f32,
            filled: true,
        }];
    }
    let step = TAU / total as f32;
    let gap = gap_radians(size).min(step / 2.0);
    (0..total)
        .map(|stage| Segment {
            start: TOP + step * stage as f32 + gap / 2.0,
            sweep: step - gap,
            filled: stage < done,
        })
        .collect()
}

/// The arc of a ring of unknown extent at `phase`: where it starts (radians)
/// and how far it sweeps. Parked at the top under reduce motion.
fn indeterminate_span(phase: f32, reduce_motion: bool) -> (f32, f32) {
    let sweep = TAU * INDETERMINATE_SHARE;
    if reduce_motion {
        return (TOP, sweep);
    }
    let phase = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    (TOP + TAU * phase, sweep)
}

/// Which segment the pulse plays on: the last one filled, `None` when
/// nothing is filled yet, when the ring is a continuous arc or when the
/// total is unknown.
fn pulsed_segment(done: u32, total: Option<u32>) -> Option<usize> {
    let total = total.filter(|total| (1..=CONTINUOUS_ABOVE).contains(total))?;
    let done = done.min(total);
    done.checked_sub(1).map(|stage| stage as usize)
}

struct StageRingProgram {
    spans: Vec<Segment>,
    continuous: bool,
    spin: Option<(f32, f32)>,
    pulsed: Option<usize>,
    pulse: Option<(f32, f32)>,
    fill: Color,
    track: Color,
    cache: Cache,
}

fn arc(center: Point, radius: f32, start: f32, sweep: f32) -> Path {
    Path::new(|builder| {
        builder.arc(canvas::path::Arc {
            center,
            radius,
            start_angle: iced::Radians(start),
            end_angle: iced::Radians(start + sweep),
        });
    })
}

impl<Message> canvas::Program<Message> for StageRingProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // Built fresh by every `stage_ring` call, as `CircularProgressProgram`:
        // `view()` runs again whenever the caller's state changes, so there
        // is never a stale cached frame.
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            let side = bounds.width.min(bounds.height);
            let stroke = stroke_width(side);
            // The room the pulse's wider stroke needs is kept all the time,
            // so the ring does not shift while it plays.
            let radius = (side - stroke - PULSE_GROW) / 2.0;
            let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
            let track = Stroke::default().with_color(self.track).with_width(stroke);
            let fill = Stroke::default().with_color(self.fill).with_width(stroke);

            if let Some((start, sweep)) = self.spin {
                frame.stroke(&Path::circle(center, radius), track);
                frame.stroke(
                    &arc(center, radius, start, sweep),
                    fill.with_line_cap(canvas::LineCap::Round),
                );
                return;
            }
            if self.continuous {
                frame.stroke(&Path::circle(center, radius), track);
            }
            for (index, segment) in self.spans.iter().enumerate() {
                if segment.sweep <= 0.0 || (self.pulsed == Some(index) && self.pulse.is_some()) {
                    continue;
                }
                let stroke = if segment.filled { fill } else { track };
                frame.stroke(&arc(center, radius, segment.start, segment.sweep), stroke);
            }
            // The segment pulsing, last: over the others, wider and fading in.
            if let (Some(index), Some((alpha, grow))) = (self.pulsed, self.pulse) {
                if let Some(segment) = self.spans.get(index) {
                    frame.stroke(
                        &arc(center, radius, segment.start, segment.sweep),
                        Stroke::default()
                            .with_color(crate::theme::scale_alpha(self.fill, alpha))
                            .with_width(stroke + grow),
                    );
                }
            }
        });
        vec![geometry]
    }
}

/// A widget that tells operations (a screen reader's reading, a test's)
/// `label` as its text, and is its content otherwise.
pub(crate) struct Spoken<'a, Message> {
    pub(crate) content: Element<'a, Message>,
    pub(crate) label: String,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Spoken<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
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
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        operation.text(None, layout.bounds(), &self.label);
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

/// What operations read from `element`: the texts it hands them, in order.
#[cfg(test)]
pub(crate) fn spoken_by(element: Element<'static, ()>) -> Vec<String> {
    use crate::internal::test_support::Harness;

    #[derive(Default)]
    struct Seen(Vec<String>);

    impl Operation for Seen {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        fn text(&mut self, _id: Option<&iced::widget::Id>, _bounds: Rectangle, text: &str) {
            self.0.push(text.to_string());
        }
    }

    let mut seen = Seen::default();
    Harness::new(element).operate(&mut seen);
    seen.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> HyprnuxTheme {
        HyprnuxTheme::new(true)
    }

    fn filled(spans: &[Segment]) -> usize {
        spans.iter().filter(|segment| segment.filled).count()
    }

    /// The gap, in radians, between a segment and the next.
    fn gap_after(spans: &[Segment], index: usize) -> f32 {
        spans[index + 1].start - (spans[index].start + spans[index].sweep)
    }

    #[test]
    fn segments_match_total() {
        let spans = segment_spans(3, 8, 96.0);
        assert_eq!(spans.len(), 8, "one arc per stage");
        assert_eq!(filled(&spans), 3);
        assert!(
            spans.iter().take(3).all(|segment| segment.filled),
            "filled from the first, in order"
        );
        let first = spans[0];
        assert!(
            (first.start - TOP).abs() < gap_radians(96.0),
            "starts at the top"
        );
        for pair in spans.windows(2) {
            assert!(pair[1].start > pair[0].start, "clockwise");
        }
        // The last arc ends before coming back to the first.
        let last = spans[7];
        assert!(last.start + last.sweep < first.start + TAU);

        // Past 24 stages: one continuous arc, the share passed.
        let spans = segment_spans(20, 40, 96.0);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].start, TOP);
        assert!((spans[0].sweep - TAU / 2.0).abs() < 1e-5, "{spans:?}");
        // 24 is the last count with gaps.
        assert_eq!(segment_spans(0, 24, 96.0).len(), 24);
        assert_eq!(segment_spans(0, 25, 96.0).len(), 1);
    }

    #[test]
    fn gap_shrinks_below_64px() {
        let gap = |size: f32| gap_after(&segment_spans(0, 8, size), 0);
        assert!((gap(96.0) - 6f32.to_radians()).abs() < 1e-5);
        assert!((gap(64.0) - 6f32.to_radians()).abs() < 1e-5);
        assert!((gap(63.0) - 3f32.to_radians()).abs() < 1e-5);
        assert!((gap(48.0) - 3f32.to_radians()).abs() < 1e-5);
        assert!(gap(48.0) < gap(96.0));
        // The stroke thickens from 96 px.
        assert_eq!(stroke_width(95.0), 4.0);
        assert_eq!(stroke_width(96.0), 6.0);
    }

    #[test]
    fn done_is_clamped() {
        // More stages than the total: full, not a ring wound past itself.
        let spans = segment_spans(12, 8, 96.0);
        assert_eq!((spans.len(), filled(&spans)), (8, 8));
        let spans = segment_spans(60, 40, 96.0);
        assert_eq!(spans.len(), 1);
        assert!((spans[0].sweep - TAU).abs() < 1e-5, "full, not 1.5 turns");
        // Drawn and read as full, without a panic.
        let over: Element<'static, ()> = stage_ring(12, Some(8), &theme()).into();
        assert_eq!(spoken_by(over), ["Step 8 of 8"]);
        // A total of zero is a ring of unknown extent.
        assert!(is_indeterminate(Some(0)) && is_indeterminate(None));
        assert!(!is_indeterminate(Some(1)));
        let zero: Element<'static, ()> = stage_ring(2, Some(0), &theme()).into();
        assert_eq!(spoken_by(zero), ["2 presses"]);
        assert_eq!(segment_spans(3, 0, 96.0).len(), 1, "no division by zero");
    }

    #[test]
    fn reduce_motion_freezes_the_indeterminate_segment() {
        assert_eq!(indeterminate_span(0.1, true), indeterminate_span(0.7, true));
        assert_eq!(indeterminate_span(0.1, true).0, TOP, "parked at the top");
        assert_ne!(
            indeterminate_span(0.1, false),
            indeterminate_span(0.7, false),
            "it turns otherwise"
        );
        let (_, sweep) = indeterminate_span(0.3, false);
        assert!((sweep - 0.3 * TAU).abs() < 1e-5, "30 % of the ring");
        // One turn per cycle, whatever the phase.
        let (start, _) = indeterminate_span(1.25, false);
        assert!((start - indeterminate_span(0.25, false).0).abs() < 1e-5);
        assert_eq!(
            indeterminate_span(f32::NAN, false),
            indeterminate_span(0.0, false)
        );
    }

    #[test]
    fn reads_step_n_of_total() {
        let theme = theme();
        let read = |ring: StageRing<'static, ()>| spoken_by(ring.into());
        assert_eq!(read(stage_ring(4, Some(8), &theme)), ["Step 4 of 8"]);
        assert_eq!(
            read(stage_ring(4, Some(8), &theme).label("Étape 4 sur 8")),
            ["Étape 4 sur 8"],
            "the caller's words, translated"
        );
        assert_eq!(read(stage_ring(3, None, &theme)), ["3 presses"]);
        assert_eq!(read(stage_ring(1, None, &theme)), ["1 press"]);
        assert_eq!(
            read(stage_ring(8, Some(8), &theme).tone(StageTone::Done)),
            ["Done"]
        );
        // The centre's own text is read too, after the ring's.
        let with_centre = stage_ring(4, Some(8), &theme).center(iced::widget::Space::new());
        assert_eq!(read(with_centre), ["Step 4 of 8"]);
    }

    #[test]
    fn the_pulse_fades_in_and_settles() {
        assert_eq!(pulse_look(1.0), None, "unset is none");
        assert_eq!(pulse_look(f32::NAN), None);
        assert_eq!(pulse_look(2.0), None);
        assert_eq!(pulse_look(0.0), Some((0.6, 2.0)), "starts dim and wide");
        let (alpha, grow) = pulse_look(0.5).unwrap();
        assert!((alpha - 0.8).abs() < 1e-6 && (grow - 1.0).abs() < 1e-6);
        assert_eq!(pulse_look(-1.0), pulse_look(0.0));
        // It plays on the last segment filled, when there is one.
        assert_eq!(pulsed_segment(4, Some(8)), Some(3));
        assert_eq!(pulsed_segment(12, Some(8)), Some(7), "cut to the total");
        assert_eq!(pulsed_segment(0, Some(8)), None);
        assert_eq!(pulsed_segment(3, None), None);
        assert_eq!(pulsed_segment(20, Some(40)), None, "continuous: none");
    }

    #[test]
    fn each_tone_has_its_own_colour() {
        let theme = theme();
        let colors = theme.colors();
        assert_eq!(StageTone::Active.color(&theme), colors.accent_graphic);
        assert_eq!(StageTone::Retry.color(&theme), colors.warning_strong);
        assert_eq!(StageTone::Error.color(&theme), colors.danger_strong);
        assert_eq!(StageTone::Done.color(&theme), colors.success_strong);
    }

    /// What the ring draws reads as a graphic (3:1) on the opaque window
    /// surface in both themes, which the plain tones do not.
    #[test]
    fn each_tone_reaches_3_to_1_on_the_window_surface() {
        for dark in [true, false] {
            let mut theme = theme();
            theme.set_dark(dark);
            for tone in [
                StageTone::Active,
                StageTone::Retry,
                StageTone::Error,
                StageTone::Done,
            ] {
                let ratio =
                    crate::contrast::contrast_ratio(tone.color(&theme), theme.opaque_base());
                assert!(ratio >= 3.0, "{tone:?} dark={dark}: {ratio:.2}");
            }
        }
    }
}
