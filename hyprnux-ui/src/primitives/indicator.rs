use std::time::Duration;

use iced::mouse;
use iced::widget::canvas::{self, Cache, Geometry, Path, Stroke};
use iced::widget::{container, progress_bar as iced_progress_bar, Canvas, Space};
use iced::{
    border, Background, Border, Color, Element, Length, Point, Rectangle, Renderer, Size,
    Subscription, Theme,
};

use crate::icons::{icon_text, IconName};
use crate::theme::HyprnuxTheme;

/// Loading spinner using the Phosphor CircleNotch icon.
/// True animation requires iced subscription ticks — this renders the static icon
/// which compositors can animate via CSS-like transforms in future. Prefer
/// [`spinner_animated`] for any spinner the user will actually watch (a
/// "Connecting…" row, a loading trailing slot) — an unmoving loading icon
/// reads as broken. Kept unchanged for a context that has no subscription
/// to wire (e.g. a static tokens/QA page).
pub fn spinner<'a, Message: 'a>(size: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    icon_text(IconName::CircleNotch, size)
        .style(theme.text_style(theme.colors().text_secondary))
        .into()
}

/// Frame-driven ticks for [`spinner_animated`] — `iced::window::frames()`,
/// the same mechanism `examples/subsurface_probe` already relies on for its
/// own continuous-redraw needs (see that binary's `subscription()` doc),
/// reused here as a small, general primitive instead of one-off code. No
/// timer/interval anywhere in this crate — matches `appearance::watch`'s
/// and `escape_pressed`'s "purely event-driven" convention: a frame only
/// arrives while iced is actually redrawing, so an idle window with no
/// animated spinner on screen costs nothing extra from including this.
///
/// Returns `Subscription<Instant>` rather than a generic
/// `Subscription<Message>` for the same reason `escape_pressed`/
/// `dialog_confirm_pressed` do (see their doc comments):
/// `Subscription::map`'s closure must be non-capturing, so a caller maps it
/// itself — e.g. `spinner_ticks().map(Message::SpinnerTick)` — and derives
/// an angle from the successive `Instant`s (or just counts ticks) in its
/// own state, passing the result to [`spinner_animated`]. Include it in a
/// consumer's own `subscription()` only while at least one animated
/// spinner is actually visible, the same "only while needed" scoping every
/// other event-driven subscription in this crate follows.
pub fn spinner_ticks() -> Subscription<std::time::Instant> {
    iced::window::frames()
}

/// A real, rotating spinner: an `accent`-colored partial ring arc drawn at
/// `angle_deg` (degrees) over a faint `border_subtle` track — for a
/// "Connecting…"/loading trailing slot where [`spinner`]'s static icon
/// would read as broken. `angle_deg` is owned by the caller and driven by
/// [`spinner_ticks`] (e.g. incrementing by a fixed per-frame step, or
/// deriving degrees from elapsed wall-clock time); this function itself is
/// a pure, stateless render, the same convention [`circular_progress`]'s
/// `value` parameter already uses.
///
/// While `theme.reduce_motion()` is on ([`HyprnuxTheme::reduce_motion`] —
/// the desktop's "Reduce motion" preference), this renders [`spinner`]'s
/// static glyph instead, ignoring `angle_deg` entirely: a "reduced" loading
/// indicator must still show *that* something is in progress, but with no
/// continuous motion at all — not a slower spin, a partial static ring, or
/// a pulsing opacity, any of which is still motion. The caller's own
/// [`spinner_ticks`] subscription can keep running (harmless: this simply
/// stops reading its output), or a caller may choose to unsubscribe from it
/// while `reduce_motion` is on to avoid the wasted redraws.
pub fn spinner_animated<'a, Message: 'a>(
    angle_deg: f32,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if theme.reduce_motion() {
        return spinner(size, theme);
    }

    let accent = theme.colors().accent;
    let track = theme.colors().border_subtle;

    Canvas::new(SpinnerProgram {
        angle_deg,
        accent,
        track,
        cache: Cache::default(),
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}

struct SpinnerProgram {
    angle_deg: f32,
    accent: Color,
    track: Color,
    cache: Cache,
}

impl<Message> canvas::Program<Message> for SpinnerProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // A fresh `SpinnerProgram` (and therefore a fresh, empty `Cache`)
        // is built by `spinner_animated` on every call, driven by the
        // caller's own state — `view()` runs again whenever `angle_deg`
        // changes, so there is never a stale cached frame to invalidate,
        // the same reasoning `CircularProgressProgram` above relies on for
        // its own `value`-keyed cache.
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
            let radius = (bounds.width.min(bounds.height) / 2.0) - 3.0;
            let stroke_width = 3.0;

            let track_path = Path::circle(center, radius);
            frame.stroke(
                &track_path,
                Stroke::default()
                    .with_color(self.track)
                    .with_width(stroke_width),
            );

            let start_angle = self.angle_deg.to_radians();
            let sweep = std::f32::consts::TAU * 0.28;
            let arc = Path::new(|builder| {
                builder.arc(canvas::path::Arc {
                    center,
                    radius,
                    start_angle: iced::Radians(start_angle),
                    end_angle: iced::Radians(start_angle + sweep),
                });
            });
            frame.stroke(
                &arc,
                Stroke::default()
                    .with_color(self.accent)
                    .with_width(stroke_width)
                    .with_line_cap(canvas::LineCap::Round),
            );
        });

        vec![geometry]
    }
}

/// The thickness of both progress bars' rail.
const PROGRESS_GIRTH: f32 = 6.0;

/// Determinate progress bar (0.0–1.0). [`PROGRESS_GIRTH`] thick, pill-radius
/// rail.
pub fn progress_bar<'a, Message: 'a>(value: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    let style = theme.progress_style();
    iced_progress_bar(0.0..=1.0, value.clamp(0.0, 1.0))
        .girth(PROGRESS_GIRTH)
        .style(style)
        .into()
}

/// One sweep of [`progress_bar_indeterminate`]'s segment across the rail.
pub const INDETERMINATE_PERIOD: Duration = Duration::from_millis(1400);

/// The share of the rail [`progress_bar_indeterminate`]'s segment covers.
const INDETERMINATE_SEGMENT: f32 = 0.3;

/// The phase of [`progress_bar_indeterminate`] `elapsed` after the bar
/// appeared: `0.0..1.0`, one cycle per [`INDETERMINATE_PERIOD`]. The caller
/// keeps the start instant and feeds `now - start` from [`spinner_ticks`].
pub fn indeterminate_phase(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / INDETERMINATE_PERIOD.as_secs_f32()).fract()
}

/// A progress bar for work of unknown size (a download before its length
/// is known): a pill segment that sweeps the rail once per cycle of
/// `phase` (`0.0..1.0`, wrapping; see [`indeterminate_phase`]), entering
/// from the left and leaving on the right. Same rail as [`progress_bar`].
///
/// Driven by the caller, like [`spinner_animated`]: subscribe to
/// [`spinner_ticks`] only while the bar is on screen. While
/// `theme.reduce_motion()` is on the segment rests at the centre whatever
/// `phase` says: still "in progress", never a moving bar, and not anchored
/// at the start where it would read as a partial value.
pub fn progress_bar_indeterminate<'a, Message: 'a>(
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let (start, end) = indeterminate_span(phase, theme.reduce_motion());
    // `progress_bar`'s own rail and fill (its style ignores the iced theme).
    let style = theme.progress_style()(&Theme::Dark);
    let border = style.border;
    // Fill portions in thousandths of the rail; a zero portion is left out,
    // since iced lays a `FillPortion(0)` child out as if it shrank.
    let portion = |share: f32| (share * 1000.0).round() as u16;
    let mut lane = iced::widget::Row::new().height(Length::Fill);
    if portion(start) > 0 {
        lane = lane.push(Space::new().width(Length::FillPortion(portion(start))));
    }
    if portion(end - start) > 0 {
        let bar = style.bar;
        lane = lane.push(
            container(Space::new())
                .width(Length::FillPortion(portion(end - start)))
                .height(Length::Fill)
                .style(move |_| pill(bar, border)),
        );
    }
    if portion(1.0 - end) > 0 {
        lane = lane.push(Space::new().width(Length::FillPortion(portion(1.0 - end))));
    }
    let rail = style.background;
    container(lane)
        .width(Length::Fill)
        .height(Length::Fixed(PROGRESS_GIRTH))
        .clip(true)
        .style(move |_| pill(rail, border))
        .into()
}

/// Where [`progress_bar_indeterminate`]'s segment lies at `phase`, as
/// `(start, end)` shares of the rail, cut to the rail.
fn indeterminate_span(phase: f32, reduce_motion: bool) -> (f32, f32) {
    if reduce_motion {
        let start = (1.0 - INDETERMINATE_SEGMENT) / 2.0;
        return (start, start + INDETERMINATE_SEGMENT);
    }
    let phase = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    let start = -INDETERMINATE_SEGMENT + phase * (1.0 + INDETERMINATE_SEGMENT);
    (
        start.max(0.0),
        (start + INDETERMINATE_SEGMENT).clamp(0.0, 1.0),
    )
}

fn pill(background: Background, border: Border) -> container::Style {
    container::Style {
        background: Some(background),
        border,
        ..container::Style::default()
    }
}

/// Ring progress indicator with center content.
/// Renders a circular arc from 0.0 to `value` (0.0–1.0).
pub fn circular_progress<'a, Message: 'a>(
    value: f32,
    size: f32,
    center_content: impl Into<Element<'a, Message>>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let accent = theme.colors().accent;
    let track = theme.colors().border_subtle;

    let ring = Canvas::new(CircularProgressProgram {
        value: value.clamp(0.0, 1.0),
        accent,
        track,
        cache: Cache::default(),
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size));

    iced::widget::stack![
        ring,
        // `center_x`/`center_y` set width/height to their argument, which
        // would clobber the fixed `size` above and break the stack
        // overlay's alignment with `ring`. `align_x`/`align_y` only
        // center the inner content.
        iced::widget::container(center_content)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .align_x(iced::Alignment::Center)
            .align_y(iced::Alignment::Center),
    ]
    .into()
}

struct CircularProgressProgram {
    value: f32,
    accent: Color,
    track: Color,
    cache: Cache,
}

impl<Message> canvas::Program<Message> for CircularProgressProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
            let radius = (bounds.width.min(bounds.height) / 2.0) - 4.0;
            let stroke_width = 4.0;

            // Track circle
            let track_path = Path::circle(center, radius);
            frame.stroke(
                &track_path,
                Stroke::default()
                    .with_color(self.track)
                    .with_width(stroke_width),
            );

            // Value arc
            if self.value > 0.0 {
                let start_angle = -std::f32::consts::FRAC_PI_2;
                let sweep = self.value * std::f32::consts::TAU;
                let arc = Path::new(|builder| {
                    builder.arc(canvas::path::Arc {
                        center,
                        radius,
                        start_angle: iced::Radians(start_angle),
                        end_angle: iced::Radians(start_angle + sweep),
                    });
                });
                frame.stroke(
                    &arc,
                    Stroke::default()
                        .with_color(self.accent)
                        .with_width(stroke_width),
                );
            }
        });

        vec![geometry]
    }
}

/// A small ring in caller-chosen colors, for a control that draws its own
/// progress (`components::install_button`): `value` `Some` fills from the
/// top, `None` is [`spinner_animated`]'s rotating arc at `angle_deg`, or,
/// under `theme.reduce_motion()`, its static glyph in `arc`. The stroke
/// scales with `size`, so a 16 px ring stays a ring.
pub(crate) fn progress_ring<'a, Message: 'a>(
    value: Option<f32>,
    angle_deg: f32,
    size: f32,
    arc: Color,
    track: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    if value.is_none() && theme.reduce_motion() {
        return spinner_glyph(size, arc, theme);
    }
    ring_canvas(value, angle_deg, size, (size / 8.0).max(1.5), arc, track)
}

/// [`spinner`]'s static glyph in `color`, centered in a `size` square: what
/// a ring that would turn shows under reduce motion.
pub(crate) fn spinner_glyph<'a, Message: 'a>(
    size: f32,
    color: Color,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    iced::widget::container(icon_text(IconName::CircleNotch, size).style(theme.text_style(color)))
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .into()
}

/// [`progress_ring`]'s drawing with a chosen `stroke` and no reduce-motion
/// fallback: the caller decides what a ring at rest looks like.
pub(crate) fn ring_canvas<'a, Message: 'a>(
    value: Option<f32>,
    angle_deg: f32,
    size: f32,
    stroke: f32,
    arc: Color,
    track: Color,
) -> Element<'a, Message> {
    Canvas::new(RingProgram {
        value: value.map(|value| value.clamp(0.0, 1.0)),
        angle_deg,
        stroke,
        arc,
        track,
        cache: Cache::default(),
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}

struct RingProgram {
    value: Option<f32>,
    angle_deg: f32,
    stroke: f32,
    arc: Color,
    track: Color,
    cache: Cache,
}

impl<Message> canvas::Program<Message> for RingProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        // Built fresh by every `progress_ring` call, as the programs above.
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            let side = bounds.width.min(bounds.height);
            let stroke_width = self.stroke;
            let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
            let radius = side / 2.0 - stroke_width / 2.0;
            frame.stroke(
                &Path::circle(center, radius),
                Stroke::default()
                    .with_color(self.track)
                    .with_width(stroke_width),
            );
            let (start, sweep) = match self.value {
                Some(value) => (-std::f32::consts::FRAC_PI_2, value * std::f32::consts::TAU),
                None => (self.angle_deg.to_radians(), std::f32::consts::TAU * 0.28),
            };
            if sweep > 0.0 {
                let arc = Path::new(|builder| {
                    builder.arc(canvas::path::Arc {
                        center,
                        radius,
                        start_angle: iced::Radians(start),
                        end_angle: iced::Radians(start + sweep),
                    });
                });
                frame.stroke(
                    &arc,
                    Stroke::default()
                        .with_color(self.arc)
                        .with_width(stroke_width)
                        .with_line_cap(canvas::LineCap::Round),
                );
            }
        });
        vec![geometry]
    }
}

/// Wi-Fi/cellular signal strength — `level` (clamped `0..=4`) bars filled
/// in `text_primary`, the rest dimmed to `border_subtle`. `level == 0`
/// additionally draws a diagonal strike through the bars (a "no signal"
/// glyph, the same crossed-out convention `IconName::WifiSlash`/`WifiX`
/// use) rather than rendering as four merely-empty bars, which alone reads
/// as "still measuring" more than "off".
pub fn signal_bars<'a, Message: 'a>(
    level: u8,
    size: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Canvas::new(SignalBarsProgram {
        level: level.min(4),
        filled: theme.colors().text_primary,
        empty: theme.colors().border_subtle,
        off_stroke: theme.colors().text_secondary,
        cache: Cache::default(),
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}

struct SignalBarsProgram {
    level: u8,
    filled: Color,
    empty: Color,
    off_stroke: Color,
    cache: Cache,
}

impl<Message> canvas::Program<Message> for SignalBarsProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            const BARS: u8 = 4;
            let gap = bounds.width * 0.10;
            let bar_width = (bounds.width - gap * (BARS as f32 - 1.0)) / BARS as f32;

            for i in 0..BARS {
                let bar_height = bounds.height * ((i + 1) as f32 / BARS as f32);
                let x = i as f32 * (bar_width + gap);
                let y = bounds.height - bar_height;
                let color = if i < self.level {
                    self.filled
                } else {
                    self.empty
                };

                frame.fill(
                    &Path::rounded_rectangle(
                        Point::new(x, y),
                        Size::new(bar_width, bar_height),
                        border::radius(bar_width * 0.25),
                    ),
                    color,
                );
            }

            if self.level == 0 {
                let inset = bounds.width * 0.08;
                let path = Path::new(|p| {
                    p.move_to(Point::new(inset, inset));
                    p.line_to(Point::new(bounds.width - inset, bounds.height - inset));
                });
                frame.stroke(
                    &path,
                    Stroke::default()
                        .with_color(self.off_stroke)
                        .with_width(bounds.width * 0.09)
                        .with_line_cap(canvas::LineCap::Round),
                );
            }
        });

        vec![geometry]
    }
}

/// A wired/Ethernet (RJ45) port glyph. Phosphor's icon set (checked
/// against the generated `IconName` list — no `Ethernet`/`Rj45`/`Cable`
/// entry exists) has no dedicated ethernet-port icon, so this is a small
/// vector glyph drawn the same way `components::window_chrome`'s
/// font-metrics-independent chrome glyphs are: a connector body with its
/// release-tab notch and contact ticks, symmetric around the frame's
/// center — a schematic RJ45 jack, not a literal cable illustration.
pub fn ethernet_glyph<'a, Message: 'a>(size: f32, theme: &HyprnuxTheme) -> Element<'a, Message> {
    Canvas::new(EthernetGlyphProgram {
        ink: theme.colors().text_primary,
        cache: Cache::default(),
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}

struct EthernetGlyphProgram {
    ink: Color,
    cache: Cache,
}

impl<Message> canvas::Program<Message> for EthernetGlyphProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let geometry = self.cache.draw(renderer, bounds.size(), |frame| {
            let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
            let body_width = bounds.width * 0.5;
            let tab_height = bounds.height * 0.12;
            let body_height = bounds.height * 0.56;
            let body_top = center.y - body_height / 2.0 + tab_height / 2.0;

            let stroke_width = (bounds.width * 0.07).max(1.0);
            let stroke = Stroke::default()
                .with_color(self.ink)
                .with_width(stroke_width)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round);

            // Release-tab notch, flush against the body's top edge.
            let tab_width = body_width * 0.32;
            let tab = Path::rectangle(
                Point::new(center.x - tab_width / 2.0, body_top - tab_height),
                Size::new(tab_width, tab_height),
            );
            frame.stroke(&tab, stroke);

            // Connector body.
            let body = Path::rounded_rectangle(
                Point::new(center.x - body_width / 2.0, body_top),
                Size::new(body_width, body_height),
                border::radius(body_width * 0.10),
            );
            frame.stroke(&body, stroke);

            // Contact ticks along the bottom edge.
            const TICKS: usize = 4;
            let ticks_span = body_width * 0.66;
            let start_x = center.x - ticks_span / 2.0;
            let bottom_y = body_top + body_height;
            let tick_length = bounds.height * 0.14;
            let tick_stroke = stroke.with_width((stroke_width * 0.7).max(1.0));

            for i in 0..TICKS {
                let x = start_x + ticks_span * (i as f32 / (TICKS - 1) as f32);
                let path = Path::new(|p| {
                    p.move_to(Point::new(x, bottom_y - stroke_width * 0.4));
                    p.line_to(Point::new(x, bottom_y + tick_length));
                });
                frame.stroke(&path, tick_stroke);
            }
        });

        vec![geometry]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The segment enters from the left, crosses, and leaves on the right
    /// within one cycle, always cut to the rail.
    #[test]
    fn the_indeterminate_segment_sweeps_the_rail_once_per_cycle() {
        assert_eq!(indeterminate_span(0.0, false), (0.0, 0.0));
        assert_eq!(indeterminate_span(1.0, false), (0.0, 0.0), "wraps");
        let (start, end) = indeterminate_span(0.5, false);
        assert!((end - start - INDETERMINATE_SEGMENT).abs() < 1e-6);
        assert!((start + end - 1.0).abs() < 1e-6, "centred halfway");
        let (start, end) = indeterminate_span(0.99, false);
        assert!(start > 0.9 && end == 1.0, "leaving: {start}..{end}");
        for phase in [-0.25, 0.1, 0.42, 0.77, 3.6, f32::NAN, f32::INFINITY] {
            let (start, end) = indeterminate_span(phase, false);
            assert!((0.0..=1.0).contains(&start) && start <= end && end <= 1.0);
        }
    }

    /// Reduced motion parks the segment at the centre, whatever the phase.
    #[test]
    fn reduced_motion_parks_the_segment_at_the_centre() {
        for phase in [0.0, 0.3, 0.9] {
            let (start, end) = indeterminate_span(phase, true);
            assert!((start + end - 1.0).abs() < 1e-6);
            assert!((end - start - INDETERMINATE_SEGMENT).abs() < 1e-6);
        }
    }

    #[test]
    fn the_phase_runs_one_cycle_per_period() {
        assert_eq!(indeterminate_phase(Duration::ZERO), 0.0);
        let half = indeterminate_phase(INDETERMINATE_PERIOD / 2);
        assert!((half - 0.5).abs() < 1e-6);
        let again = indeterminate_phase(INDETERMINATE_PERIOD * 3 + INDETERMINATE_PERIOD / 4);
        assert!((again - 0.25).abs() < 1e-4);
    }
}
