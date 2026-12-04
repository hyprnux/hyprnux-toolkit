//! Placeholders at final size for content that has not arrived,
//! so a page never jumps when it does and is never blank while it loads:
//! a line of text, a block (an image, a card), a circle (an icon).
//!
//! Pure drawings: the caller owns the movement, as it owns
//! `spinner_animated`'s angle. It subscribes to [`skeleton_ticks`] while a
//! skeleton is on screen and passes [`skeleton_phase`] of the time since
//! loading began. The fill is `text_primary` at a low alpha over whatever
//! surface the skeleton sits on, so it reads on a card and on the window
//! alike, with a soft band sweeping across the view: every
//! skeleton in it draws its own slice of the same band, so lines and blocks
//! read as one reflection passing. The view is the nearest scrollable's
//! visible area, not the window: two scroll areas side by side (a sidebar
//! and a page) or a horizontal strip each run their own band, at the same
//! pace but not in step. Under `theme.reduce_motion()` it
//! is a fixed mid-tone, whatever the phase.

use std::time::Duration;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::{
    Background, Border, Color, Element, Gradient, Length, Radians, Rectangle, Size, Subscription,
};

use crate::theme::HyprnuxTheme;
use crate::tokens::skeleton::{
    SKELETON_BASE, SKELETON_PEAK, SKELETON_PERIOD, SKELETON_SWEEP_HALF_WIDTH,
};

/// A line standing in for text: `height` is usually the text's size, the
/// width its expected length.
pub fn skeleton_line<'a, Message: 'a>(
    width: Length,
    height: f32,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    shape(width, Length::Fixed(height), height / 2.0, phase, theme)
}

/// A block standing in for an image, a banner or a card.
pub fn skeleton_block<'a, Message: 'a>(
    width: Length,
    height: Length,
    radius: f32,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    shape(width, height, radius, phase, theme)
}

/// A circle standing in for an avatar or a round icon.
pub fn skeleton_circle<'a, Message: 'a>(
    diameter: f32,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let side = Length::Fixed(diameter);
    shape(side, side, diameter / 2.0, phase, theme)
}

/// Frame-driven ticks for a skeleton's movement: `iced::window::frames()`,
/// as [`crate::primitives::spinner_ticks`], never a timer. Subscribe only
/// while a skeleton is on screen. Under reduce motion the fill stays
/// still, so this is no subscription at all and the window stays idle.
pub fn skeleton_ticks(theme: &HyprnuxTheme) -> Subscription<std::time::Instant> {
    if theme.reduce_motion() {
        Subscription::none()
    } else {
        iced::window::frames()
    }
}

/// Where in its cycle a skeleton is `elapsed` after loading began, from 0
/// to 1: the `phase` every skeleton here takes.
pub fn skeleton_phase(elapsed: Duration) -> f32 {
    let period = SKELETON_PERIOD.as_secs_f32();
    (elapsed.as_secs_f32() % period) / period
}

fn shape<'a, Message: 'a>(
    width: Length,
    height: Length,
    radius: f32,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(Shape {
        width,
        height,
        radius,
        phase,
        ink: theme.text_primary(),
        reduce_motion: theme.reduce_motion(),
    })
}

/// A skeleton shape. It draws itself, because its slice of the band
/// depends on where it stands in the view.
struct Shape {
    width: Length,
    height: Length,
    radius: f32,
    phase: f32,
    ink: Color,
    reduce_motion: bool,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Shape {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        let background = fill(self.phase, self.ink, self.reduce_motion, bounds, *viewport);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: Border {
                    radius: self.radius.into(),
                    ..Border::default()
                },
                ..renderer::Quad::default()
            },
            background,
        );
    }
}

/// Where the band's center stands at `phase`, in the view's coordinates:
/// it travels past both edges of `view`, so it enters and leaves it
/// instead of appearing at its edge.
fn band_center(phase: f32, view: Rectangle) -> f32 {
    let start = view.x - SKELETON_SWEEP_HALF_WIDTH;
    let end = view.x + view.width + SKELETON_SWEEP_HALF_WIDTH;
    start + phase * (end - start)
}

/// The fill of a skeleton at `bounds` at `phase`: its slice of the band
/// crossing `view`, or the mid-tone under reduce motion.
fn fill(
    phase: f32,
    ink: Color,
    reduce_motion: bool,
    bounds: Rectangle,
    view: Rectangle,
) -> Background {
    let at = |alpha: f32| Color { a: alpha, ..ink };
    if reduce_motion {
        return Background::Color(at((SKELETON_BASE + SKELETON_PEAK) / 2.0));
    }
    // In the shape's own units, 0 at its left edge and 1 at its right.
    let center = (band_center(phase, view) - bounds.x) / bounds.width;
    let width = SKELETON_SWEEP_HALF_WIDTH / bounds.width;
    if center + width <= 0.0 || center - width >= 1.0 {
        return Background::Color(at(SKELETON_BASE));
    }
    let gradient = sweep_stops(center, width).into_iter().fold(
        iced::gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2)),
        |linear, (offset, alpha)| linear.add_stop(offset, at(alpha)),
    );
    Background::Gradient(Gradient::Linear(gradient))
}

/// The sweep's gradient stops, `(offset, alpha)`: [`SKELETON_BASE`]
/// everywhere but a triangle rising to [`SKELETON_PEAK`] at `center`,
/// `width` wide on each side. Only offsets inside the shape are kept, and
/// the ends carry the band's value there, so the gradient is exact.
fn sweep_stops(center: f32, width: f32) -> Vec<(f32, f32)> {
    let alpha_at = |x: f32| {
        let rise = (1.0 - (x - center).abs() / width).max(0.0);
        SKELETON_BASE + (SKELETON_PEAK - SKELETON_BASE) * rise
    };
    let mut offsets = vec![0.0, center - width, center, center + width, 1.0];
    offsets.retain(|x| (0.0..=1.0).contains(x));
    offsets.sort_by(f32::total_cmp);
    offsets.dedup();
    offsets.into_iter().map(|x| (x, alpha_at(x))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phase_runs_from_0_to_1_over_one_period() {
        assert_eq!(skeleton_phase(Duration::ZERO), 0.0);
        let half = SKELETON_PERIOD / 2;
        assert!((skeleton_phase(half) - 0.5).abs() < 1e-4);
        // `Duration * 3` in f32 is off by about 1e-4.
        assert!((skeleton_phase(SKELETON_PERIOD * 3 + half) - 0.5).abs() < 1e-3);
    }

    /// One band for every shape. A short line and a wide block side
    /// by side in a 1000 px view: where the band's center stands over the
    /// line, the block (past the band) is at the base, and the band's
    /// center falls at the same view x in both shapes' own units.
    #[test]
    fn one_band_crosses_every_shape_at_the_same_place() {
        let view = Rectangle::new(iced::Point::ORIGIN, Size::new(1000.0, 800.0));
        let line = Rectangle::new(iced::Point::new(100.0, 10.0), Size::new(80.0, 12.0));
        let block = Rectangle::new(iced::Point::new(600.0, 10.0), Size::new(300.0, 200.0));
        // The phase that puts the band's center at x = 140, over the line.
        let span = view.width + 2.0 * SKELETON_SWEEP_HALF_WIDTH;
        let phase = (140.0 + SKELETON_SWEEP_HALF_WIDTH) / span;
        assert!((band_center(phase, view) - 140.0).abs() < 1e-3);
        let ink = Color::WHITE;
        assert!(matches!(
            fill(phase, ink, false, line, view),
            Background::Gradient(_)
        ));
        assert_eq!(
            fill(phase, ink, false, block, view),
            Background::Color(Color {
                a: SKELETON_BASE,
                ..ink
            })
        );
        // Later, over the block's left part: the line is back at the base.
        let later = (700.0 + SKELETON_SWEEP_HALF_WIDTH) / span;
        assert!(matches!(
            fill(later, ink, false, block, view),
            Background::Gradient(_)
        ));
        assert_eq!(
            fill(later, ink, false, line, view),
            Background::Color(Color {
                a: SKELETON_BASE,
                ..ink
            })
        );
    }

    #[test]
    fn the_sweep_peaks_at_its_center_and_stays_inside_the_shape() {
        let stops = sweep_stops(0.5, 0.2);
        let offsets: Vec<f32> = stops.iter().map(|(x, _)| *x).collect();
        assert_eq!(offsets, [0.0, 0.3, 0.5, 0.7, 1.0]);
        assert!((stops[2].1 - SKELETON_PEAK).abs() < 1e-6);
        assert!((stops[0].1 - SKELETON_BASE).abs() < 1e-6);
        // Entering from the left: only the band's trailing half shows, and
        // the first stop carries its value at the edge.
        let entering = sweep_stops(-0.1, 0.2);
        assert_eq!(entering.len(), 3);
        assert!(entering[0].1 > SKELETON_BASE);
        assert!(entering.iter().all(|(x, _)| (0.0..=1.0).contains(x)));
    }

    #[test]
    fn reduce_motion_fixes_the_fill() {
        let view = Rectangle::new(iced::Point::ORIGIN, Size::new(1000.0, 800.0));
        let shape = Rectangle::new(iced::Point::new(100.0, 10.0), Size::new(300.0, 20.0));
        let at = |phase| fill(phase, Color::WHITE, true, shape, view);
        assert_eq!(at(0.0), at(0.37));
        assert_eq!(
            at(0.0),
            Background::Color(Color {
                a: (SKELETON_BASE + SKELETON_PEAK) / 2.0,
                ..Color::WHITE
            })
        );
    }
}
