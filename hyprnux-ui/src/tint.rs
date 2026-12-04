//! A tint drawn from an image (an app's icon): a two-stop gradient in the
//! icon's own colour, softened into the window's tint for the theme, and an
//! ink that reads on all of it. For a tinted plate behind an icon, a card's
//! backdrop, a page's banner.
//!
//! The ink is white or black, whichever reads better, and the stops are
//! moved toward the far pole until it reaches [`INK_CONTRAST`] on every
//! colour between them, both stops and the blends a renderer draws in
//! between: the guarantee is on what shows, not on the icon's raw colour.

use iced::{Color, Gradient, Radians};

use crate::appearance::{from_rgba, to_rgba};
use crate::contrast::{composite, contrast_ratio};
use crate::theme::HyprnuxTheme;
use crate::tokens::tint as tokens;

/// The ratio the ink holds on the whole gradient: WCAG AA for body text,
/// with the margin `accent_strong` keeps for antialiased glyph edges.
pub const INK_CONTRAST: f32 = 4.7;

/// A pixel weighs this much more for each unit of saturation: grey
/// outlines and white glyphs lose to the colour that makes an icon.
const SATURATION_WEIGHT: f32 = 4.0;

/// Pixels more transparent than this don't count.
const MIN_ALPHA: u8 = 64;

/// A gradient and the ink that reads on it, from [`tint_from_rgba`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    /// The gradient's first stop, the icon's colour.
    pub start: Color,
    /// Its last, faded toward the window's tint.
    pub end: Color,
    /// White or black, at [`INK_CONTRAST`] on both stops and between.
    pub ink: Color,
}

impl Tint {
    /// The gradient from `start` to `end`, at `angle` (`0` runs upward,
    /// `π/2` to the right, as `iced::gradient::Linear` measures).
    pub fn gradient(&self, angle: impl Into<Radians>) -> Gradient {
        Gradient::Linear(
            iced::gradient::Linear::new(angle)
                .add_stop(0.0, self.start)
                .add_stop(1.0, self.end),
        )
    }
}

/// The [`Tint`] of an RGBA8 image `width` × `height` (an icon), for
/// `theme`'s mode. An image with no colour of its own (fully transparent,
/// too small for its size, empty) gets the window's neutral tint. Pure:
/// call it once per image, not per frame.
pub fn tint_from_rgba(rgba: &[u8], width: u32, height: u32, theme: &HyprnuxTheme) -> Tint {
    let ground = theme.opaque_base();
    let pixels = (width as usize) * (height as usize);
    let rgba = rgba.get(..pixels * 4).unwrap_or(&[]);
    let base = match dominant(rgba) {
        Some(colour) => {
            let soften = if theme.is_dark() {
                tokens::SOFTEN_DARK
            } else {
                tokens::SOFTEN_LIGHT
            };
            mix(colour, ground, soften)
        }
        None => return neutral(theme),
    };
    with_ink(base, mix(base, ground, tokens::FADE))
}

/// The tint of an image with no colour of its own: the window's own tint,
/// a touch toward its text, for a plate or a card with no icon to draw
/// from. Like [`tint_from_rgba`], compute it once per theme change.
pub fn neutral(theme: &HyprnuxTheme) -> Tint {
    let ground = theme.opaque_base();
    let base = composite(
        Color {
            a: 0.12,
            ..theme.text_primary()
        },
        ground,
    );
    with_ink(base, mix(base, ground, tokens::FADE))
}

/// A small tile of `tint` behind an icon (a sidebar entry's), and the
/// icon's ink: `tint` made opaque over the window's tint, a little toward
/// it in the dark theme; white unless the tile is light, the fill moved
/// until the ink holds 3:1, WCAG's floor for an icon.
pub fn tile_colors(tint: Color, theme: &HyprnuxTheme) -> (Color, Color) {
    let ground = theme.opaque_base();
    let opaque = composite(tint, ground);
    let soften = if theme.is_dark() {
        tokens::TILE_SOFTEN_DARK
    } else {
        0.0
    };
    let fill = mix(opaque, ground, soften);
    // White as a vivid tile's glyph, as the boards draw it, whenever a
    // little darkening gets it to the floor; black on a light tile.
    let ink = if contrast_ratio(Color::WHITE, fill) >= tokens::TILE_WHITE_FROM {
        Color::WHITE
    } else {
        Color::BLACK
    };
    let pushed = {
        use hyprnux_appearance::color::accent::with_contrast;
        from_rgba(with_contrast(to_rgba(fill), to_rgba(ink), TILE_CONTRAST))
    };
    (pushed, ink)
}

/// The ratio a tile's glyph holds on it: WCAG's floor for an icon.
const TILE_CONTRAST: f32 = 3.0;

/// The weighted mean colour of the visible pixels, saturated ones weighing
/// more, or `None` with none visible.
fn dominant(rgba: &[u8]) -> Option<Color> {
    let (mut r, mut g, mut b, mut total) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for pixel in rgba.as_chunks::<4>().0 {
        if pixel[3] < MIN_ALPHA {
            continue;
        }
        let [pr, pg, pb] = [pixel[0], pixel[1], pixel[2]].map(|c| f32::from(c) / 255.0);
        let saturation = pr.max(pg).max(pb) - pr.min(pg).min(pb);
        let weight = f32::from(pixel[3]) / 255.0 * (1.0 + SATURATION_WEIGHT * saturation);
        r += pr * weight;
        g += pg * weight;
        b += pb * weight;
        total += weight;
    }
    (total > 0.0).then(|| Color::from_rgb(r / total, g / total, b / total))
}

/// `a` mixed toward `b` by `t`, opaque.
fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

/// The ratio `ink` holds on the worst colour of the gradient
/// ([`gradient_samples`]).
pub(crate) fn worst_ratio(start: Color, end: Color, ink: Color) -> f32 {
    gradient_samples(start, end)
        .map(|colour| contrast_ratio(ink, colour))
        .fold(f32::INFINITY, f32::min)
}

/// The colours a renderer can draw between `start` and `end`, sampled at
/// eleven points, blended in sRGB and in linear light (a renderer does
/// one or the other).
pub(crate) fn gradient_samples(start: Color, end: Color) -> impl Iterator<Item = Color> {
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let srgb = |c: f32| {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    };
    (0..=10).flat_map(move |step| {
        let t = step as f32 / 10.0;
        let in_linear = Color::from_rgb(
            srgb(linear(start.r) + (linear(end.r) - linear(start.r)) * t),
            srgb(linear(start.g) + (linear(end.g) - linear(start.g)) * t),
            srgb(linear(start.b) + (linear(end.b) - linear(start.b)) * t),
        );
        [mix(start, end, t), in_linear]
    })
}

/// The ink that reads better on `start`..`end`, and the stops moved toward
/// the other pole until it holds [`INK_CONTRAST`] on the whole gradient.
fn with_ink(start: Color, end: Color) -> Tint {
    let floor = INK_CONTRAST;
    let ink = if worst_ratio(start, end, Color::WHITE) >= worst_ratio(start, end, Color::BLACK) {
        Color::WHITE
    } else {
        Color::BLACK
    };
    let pushed = |colour: Color, target: f32| {
        use hyprnux_appearance::color::accent::with_contrast;
        from_rgba(with_contrast(to_rgba(colour), to_rgba(ink), target))
    };
    // Each stop at the target, then a little past it while a blend between
    // them still falls short: two colours of one hue blend close to their
    // stops, so this ends within a few rounds.
    let mut target = floor;
    loop {
        let tint = Tint {
            start: pushed(start, target),
            end: pushed(end, target),
            ink,
        };
        // At 21 both stops are the pole opposite the ink: the gradient is
        // one colour at 21:1, so the loop always ends with the guarantee.
        if worst_ratio(tint.start, tint.end, ink) >= floor || target >= 21.0 {
            debug_assert!(worst_ratio(tint.start, tint.end, ink) >= floor);
            return tint;
        }
        target += 0.25;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `side` × `side` image of one colour, with `alpha`.
    fn solid(rgb: [u8; 3], alpha: u8, side: u32) -> Vec<u8> {
        (0..side * side)
            .flat_map(|_| [rgb[0], rgb[1], rgb[2], alpha])
            .collect()
    }

    /// Half white, half `rgb`: an icon with a white glyph on its colour.
    fn glyph_on(rgb: [u8; 3]) -> Vec<u8> {
        (0..64u32)
            .flat_map(|i| {
                if i % 2 == 0 {
                    [255, 255, 255, 255]
                } else {
                    [rgb[0], rgb[1], rgb[2], 255]
                }
            })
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

    /// The ink reads on every colour of the gradient shown, for light,
    /// dark, vivid, two-tone and transparent icons, in both themes.
    #[test]
    fn the_ink_reads_on_the_whole_gradient() {
        let images = [
            ("white", solid([250, 250, 250], 255, 8)),
            ("black", solid([5, 5, 5], 255, 8)),
            ("yellow", solid([245, 217, 10], 255, 8)),
            ("blue", solid([30, 90, 220], 255, 8)),
            ("mid grey", solid([128, 128, 128], 255, 8)),
            ("glyph on red", glyph_on([210, 40, 40])),
            ("transparent", solid([255, 0, 0], 0, 8)),
        ];
        for theme in themes() {
            for (name, image) in &images {
                let tint = tint_from_rgba(image, 8, 8, &theme);
                let worst = worst_ratio(tint.start, tint.end, tint.ink);
                assert!(
                    worst >= INK_CONTRAST,
                    "{name}: {worst} (dark {})",
                    theme.is_dark()
                );
            }
        }
    }

    /// The tint keeps the icon's hue, and the colour wins over a white
    /// glyph drawn on it.
    #[test]
    fn the_tint_follows_the_icon() {
        for theme in themes() {
            let red = tint_from_rgba(&glyph_on([210, 40, 40]), 8, 8, &theme);
            assert!(
                red.start.r > red.start.g && red.start.r > red.start.b,
                "{:?}",
                red.start
            );
            let blue = tint_from_rgba(&solid([30, 90, 220], 255, 8), 8, 8, &theme);
            assert!(blue.start.b > blue.start.r, "{:?}", blue.start);
        }
    }

    /// An image with nothing visible, or shorter than its size says, gets
    /// the window's neutral tint.
    #[test]
    fn an_image_with_no_colour_gets_the_neutral_tint() {
        for theme in themes() {
            let transparent = tint_from_rgba(&solid([255, 0, 0], 0, 8), 8, 8, &theme);
            let short = tint_from_rgba(&[255, 0, 0, 255], 8, 8, &theme);
            let empty = tint_from_rgba(&[], 0, 0, &theme);
            assert_eq!(transparent, empty);
            assert_eq!(short, empty);
            // The window's own tint: hardly any colour.
            let c = empty.start;
            let saturation = c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b);
            assert!(saturation < 0.15, "{c:?}");
        }
    }
}
