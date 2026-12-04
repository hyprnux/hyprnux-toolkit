//! A full-width band in a [`Tint`]'s gradient: an app page's
//! header in the app's own colour, its text in the tint's ink.
//!
//! ```ignore
//! let ink = components::band_ink(tint, &theme);
//! components::tinted_band(header, tint, BandOptions::default(), &theme)
//! ```
//!
//! The gradient is opaque, with or without glass: a [`Tint`]'s stops are
//! already composited over the window's opaque tint, which is what lets
//! its ink hold [`crate::tint::INK_CONTRAST`] on every colour of the band.
//! A band with no tint of its own (an app with no icon) takes the window's
//! neutral one ([`crate::tint::neutral`]).
//!
//! Text inside takes the ink by default. Anything that sets its own colour
//! (an icon, a secondary line) takes it from [`band_ink`]: the primary ink,
//! and a softer one for secondary lines that still holds
//! [`tokens::BAND_SECONDARY_CONTRAST`] on the whole gradient.

use iced::widget::container;
use iced::{Background, Border, Color, Element, Length, Radians};

use crate::contrast::{composite, contrast_ratio};
use crate::theme::HyprnuxTheme;
use crate::tint::{gradient_samples, neutral, Tint};
use crate::tokens::tint as tokens;

/// How a [`tinted_band`] is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandOptions {
    /// The gradient's direction (`Tint::gradient`'s measure: `0` runs
    /// upward, `π/2` to the right).
    pub angle: Radians,
    /// A fixed height, or `None` for the content's own.
    pub height: Option<f32>,
    /// The space around the content, or `None` for the theme's large
    /// spacing.
    pub padding: Option<f32>,
    /// Rounded with the theme's large radius, or square (a band that runs
    /// to the window's edges).
    pub rounded: bool,
}

impl Default for BandOptions {
    fn default() -> Self {
        Self {
            angle: Radians(tokens::BAND_ANGLE),
            height: None,
            padding: None,
            rounded: true,
        }
    }
}

/// The inks of a [`tinted_band`], from [`band_ink`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandInk {
    /// The tint's ink, at [`crate::tint::INK_CONTRAST`] on the whole band:
    /// titles, icons, body text.
    pub primary: Color,
    /// The ink at [`tokens::BAND_SECONDARY_ALPHA`], raised until it holds
    /// [`tokens::BAND_SECONDARY_CONTRAST`] on the whole band: a summary, a
    /// meta line.
    pub secondary: Color,
}

/// The inks that read on a band of `tint` (or the window's neutral tint).
/// Pure: compute it with the tint, not per frame.
pub fn band_ink(tint: Option<Tint>, theme: &HyprnuxTheme) -> BandInk {
    let tint = tint.unwrap_or_else(|| neutral(theme));
    let holds = |alpha: f32| {
        let ink = Color {
            a: alpha,
            ..tint.ink
        };
        gradient_samples(tint.start, tint.end).all(|under| {
            contrast_ratio(composite(ink, under), under) >= tokens::BAND_SECONDARY_CONTRAST
        })
    };
    // In whole percents, from the token up: the full ink holds at least
    // that already, so 100 % is the last resort.
    let from = (tokens::BAND_SECONDARY_ALPHA * 100.0).round() as u32;
    let alpha = (from..=100)
        .map(|percent| percent as f32 / 100.0)
        .find(|alpha| holds(*alpha))
        .unwrap_or(1.0);
    BandInk {
        primary: tint.ink,
        secondary: Color {
            a: alpha,
            ..tint.ink
        },
    }
}

/// `content` on a full-width band of `tint`'s gradient (or the window's
/// neutral tint), its text in the tint's ink.
pub fn tinted_band<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tint: Option<Tint>,
    options: BandOptions,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = band_style(tint.unwrap_or_else(|| neutral(theme)), &options, theme);
    container(content)
        .width(Length::Fill)
        .height(options.height.map_or(Length::Shrink, Length::Fixed))
        .padding(options.padding.unwrap_or(theme.spacing().lg))
        .style(move |_| style)
        .into()
}

/// A band's look: `tint`'s gradient at `options.angle`, its ink as the
/// text colour, rounded or square.
fn band_style(tint: Tint, options: &BandOptions, theme: &HyprnuxTheme) -> container::Style {
    let radius = if options.rounded {
        theme.radii().large
    } else {
        0.0
    };
    container::Style {
        background: Some(Background::Gradient(tint.gradient(options.angle))),
        text_color: Some(tint.ink),
        border: Border {
            radius: radius.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tint::{tint_from_rgba, worst_ratio, INK_CONTRAST};

    /// An 8 × 8 icon of one colour.
    fn solid(rgb: [u8; 3]) -> Vec<u8> {
        (0..64)
            .flat_map(|_| [rgb[0], rgb[1], rgb[2], 255])
            .collect()
    }

    fn themes() -> Vec<HyprnuxTheme> {
        [true, false]
            .into_iter()
            .map(|dark| {
                let mut theme = HyprnuxTheme::new(true);
                theme.set_dark(dark);
                theme
            })
            .collect()
    }

    /// The table of icon colours a band is checked on: the hue wheel in
    /// three lightnesses, the greys, and the extremes that push a tint to
    /// its limits (pale yellow, deep navy, pure white and black).
    fn table() -> Vec<[u8; 3]> {
        let mut colours = Vec::new();
        for hue in 0..12 {
            let h = hue as f32 / 12.0;
            for (saturation, value) in [(0.9, 0.95), (0.8, 0.6), (0.5, 0.3)] {
                colours.push(hsv(h, saturation, value));
            }
        }
        colours.extend([
            [0, 0, 0],
            [64, 64, 64],
            [128, 128, 128],
            [192, 192, 192],
            [255, 255, 255],
            [250, 240, 120],
            [10, 20, 70],
        ]);
        colours
    }

    fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
        let i = (h * 6.0).floor();
        let f = h * 6.0 - i;
        let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
        let (r, g, b) = match i as i32 % 6 {
            0 => (v, t, p),
            1 => (q, v, p),
            2 => (p, v, t),
            3 => (p, q, v),
            4 => (t, p, v),
            _ => (v, p, q),
        };
        [r, g, b].map(|c| (c * 255.0).round() as u8)
    }

    /// Both inks read on every colour of the band, for every icon of the
    /// table and the neutral tint, in both themes: the primary at the
    /// tint's 4.7:1, the secondary at WCAG AA (4.5:1), blended over each
    /// colour it sits on.
    #[test]
    fn both_inks_read_on_every_tint_of_the_table() {
        for theme in themes() {
            let tints = table()
                .into_iter()
                .map(|rgb| Some(tint_from_rgba(&solid(rgb), 8, 8, &theme)))
                .chain([None]);
            for tint in tints {
                let ink = band_ink(tint, &theme);
                let shown = tint.unwrap_or_else(|| neutral(&theme));
                assert!(
                    worst_ratio(shown.start, shown.end, ink.primary) >= INK_CONTRAST,
                    "{tint:?} dark {}",
                    theme.is_dark()
                );
                let worst = gradient_samples(shown.start, shown.end)
                    .map(|under| contrast_ratio(composite(ink.secondary, under), under))
                    .fold(f32::INFINITY, f32::min);
                assert!(
                    worst >= tokens::BAND_SECONDARY_CONTRAST,
                    "{tint:?}: {worst} (dark {})",
                    theme.is_dark()
                );
                assert!(ink.secondary.a >= tokens::BAND_SECONDARY_ALPHA);
            }
        }
    }

    /// The secondary ink stays as soft as the tint allows: at the token
    /// where that already reads, raised only where it doesn't. A flat
    /// 85 % falls short on part of the table in both themes, which is why
    /// it is raised at all.
    #[test]
    fn the_secondary_ink_is_raised_only_where_needed() {
        for theme in themes() {
            let alphas: Vec<f32> = table()
                .into_iter()
                .map(|rgb| {
                    band_ink(Some(tint_from_rgba(&solid(rgb), 8, 8, &theme)), &theme)
                        .secondary
                        .a
                })
                .collect();
            assert!(alphas.contains(&tokens::BAND_SECONDARY_ALPHA), "{alphas:?}");
            assert!(
                alphas.iter().any(|&a| a > tokens::BAND_SECONDARY_ALPHA),
                "{alphas:?}"
            );
            assert!(alphas.iter().all(|&a| a <= 1.0));
        }
    }

    /// The band draws the tint's gradient at its angle with its ink as the
    /// text colour; the inks of a band with no tint are the neutral one's.
    #[test]
    fn the_band_draws_its_tint_and_falls_back_to_neutral() {
        let theme = &themes()[0];
        let red = tint_from_rgba(&solid([210, 40, 40]), 8, 8, theme);
        let options = BandOptions::default();
        let style = band_style(red, &options, theme);
        assert_eq!(
            style.background,
            Some(Background::Gradient(red.gradient(options.angle)))
        );
        assert_eq!(style.text_color, Some(red.ink));
        assert_eq!(style.border.radius, theme.radii().large.into());
        let square = band_style(
            red,
            &BandOptions {
                rounded: false,
                ..options
            },
            theme,
        );
        assert_eq!(square.border.radius, 0.0.into());
        assert_eq!(band_ink(None, theme).primary, neutral(theme).ink);
        // It builds as an element, the gradient and all.
        // font-scan-allow: a test's content, never drawn.
        let _: Element<'_, ()> = tinted_band(iced::widget::text("Title"), None, options, theme);
    }
}
