//! Right-edge text fade, shared by [`crate::components::
//! option_picker`]'s row list and [`crate::primitives::form_controls`]'s
//! dropdown trigger label (a long trigger value running under the
//! trailing caret icon). Long text that overflows its row/label area —
//! `option_picker`'s `OptionRowStyle::Sample` label/sample lines on a panel
//! narrower than the line (routine for the sample pangram, drawn in
//! whatever font it's showcasing), or a long pick_list/option_picker
//! trigger value — fades the last [`fade_width_for`] px to transparent
//! at that area's own right edge instead of hard-clipping. See
//! [`fill_line_with_fade`]'s own doc for why this can't be a gradient
//! painted over the text.

use iced::advanced::text::{Alignment as TextAlignment, Paragraph as _, Text as CoreText};
use iced::alignment::Vertical;
use iced::widget::canvas::{self, Text as CanvasText};
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::{Color, Font, Pixels, Point, Rectangle, Size};

/// How many discrete alpha steps approximate the fade — see
/// [`fill_line_with_fade`]'s doc for why a real per-pixel alpha gradient
/// isn't available here, only this stepped analogue of one. Six keeps the
/// steps themselves imperceptible at the ~24-32px width [`fade_width_for`]
/// produces, without redrawing (and re-shaping — see [`line_width`]) the
/// line many more times than that.
pub(crate) const FADE_BANDS: usize = 6;

/// The fade band's own width in px for a line drawn at font `size` — "a
/// short fade-out... over ~24-32px, scaled with text size". Every caller's
/// label/sample line already grows with `theme.text_scale()` through its
/// own font size, so scaling this off `size` rather than a fixed constant
/// gets that scaling for free.
pub(crate) fn fade_width_for(size: f32) -> f32 {
    (size * 1.8).clamp(24.0, 32.0)
}

/// Whether a line whose shaped width is `text_width`, drawn starting at
/// `text_x`, overflows a row whose drawable area ends at `row_right` — and
/// if so, the fade band's own `(start, end)`. `end` is always `row_right`;
/// `start` sits `fade_width` px back from it, clamped to `text_x..=
/// row_right` (never before the line starts — a fade wider than the
/// overflow itself, or than the whole line, still fades the entire line —
/// and never past `row_right` either, the degenerate case of a row
/// narrower than `text_x` itself, which would otherwise invert the span).
/// `None` when the line already fits — the pure decision
/// [`fill_line_with_fade`] feeds a real, shaped measurement into; see the
/// `tests` module below for the edge cases.
pub(crate) fn overflow_fade(
    text_x: f32,
    row_right: f32,
    text_width: f32,
    fade_width: f32,
) -> Option<(f32, f32)> {
    if text_width <= row_right - text_x {
        return None;
    }
    let start = (row_right - fade_width).max(text_x).min(row_right);
    Some((start, row_right))
}

/// The real, shaped width of one line — the same cosmic-text pipeline
/// `Frame::fill_text` itself uses to lay `text` out (`Shaping::default()`
/// matches `CanvasText::default()`'s own field, so this measures exactly
/// what would be drawn), via the renderer's own `Paragraph` associated
/// type rather than a byte-count/average-glyph-width guess —
/// `option_picker`'s whole reason to exist is per-font previews (that
/// module's own doc), and `form_controls`'s dropdown trigger can show an
/// arbitrarily long option/device name, so an approximation would
/// be wrong precisely for the rows/labels this feature targets. Not
/// unit-tested (see [`overflow_fade`]'s doc): it needs a live font system,
/// which a plain `#[test]` doesn't have.
pub fn line_width(content: &str, font: Font, size: f32) -> f32 {
    type Measured = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;
    Measured::with_text(CoreText {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: LineHeight::default(),
        font,
        align_x: TextAlignment::default(),
        align_y: Vertical::Top,
        shaping: Shaping::default(),
        wrapping: Wrapping::None,
    })
    .min_width()
}

/// Draws one line inside `row`, fading it to transparent over the last
/// `fade_width` px if it overflows `row`'s own right edge — otherwise
/// exactly `frame.fill_text(text)`, unchanged.
///
/// A gradient painted *after* the text can't do this: every `fill_text`
/// call in a `Frame` composites on top of every fill/stroke in it
/// regardless of call order (`canvas::Frame::fill_text`'s own doc, "all
/// text will be rendered on top of all the layers of a Canvas" — confirmed
/// by the wgpu backend, which buffers fills and text in two separate lists
/// and draws all of one then all of the other). So instead this redraws
/// the same line [`FADE_BANDS`] times, each clipped
/// ([`canvas::Frame::with_clip`]) to a narrower vertical strip than the
/// last with a lower alpha than the last — cheap (`fill_text` only ever
/// pushes a `Text` record here; no tessellation runs for it) and, since
/// every strip is disjoint, exactly as correct as a true alpha gradient
/// would be, just stepped rather than smooth — the discrete analogue of a
/// CSS `mask-image` linear-gradient, which is the only kind of "gradient"
/// that ever actually applies to *text* here (a gradient *fill*, the other
/// kind `canvas` supports, fills a `Path`'s interior with interpolated
/// color — orthogonal to fading existing glyphs to transparent).
pub(crate) fn fill_line_with_fade(
    frame: &mut canvas::Frame,
    row: Rectangle,
    mut text: CanvasText,
    fade_width: f32,
) {
    let row_right = row.x + row.width;
    let text_width = line_width(&text.content, text.font, text.size.0);
    let Some((fade_start, fade_end)) =
        overflow_fade(text.position.x, row_right, text_width, fade_width)
    else {
        frame.fill_text(text);
        return;
    };

    // The un-faded portion, clipped so nothing past `fade_start` draws at
    // full opacity (without this, the unclipped glyphs would simply keep
    // going underneath the bands below, defeating them).
    frame.with_clip(
        Rectangle::new(
            Point::new(row.x, row.y),
            Size::new(fade_start - row.x, row.height),
        ),
        |clipped| clipped.fill_text(text.clone()),
    );

    let base_color = text.color;
    let band_width = (fade_end - fade_start) / FADE_BANDS as f32;
    for band in 0..FADE_BANDS {
        let alpha = 1.0 - (band + 1) as f32 / FADE_BANDS as f32;
        text.color = Color {
            a: base_color.a * alpha,
            ..base_color
        };
        frame.with_clip(
            Rectangle::new(
                Point::new(fade_start + band_width * band as f32, row.y),
                Size::new(band_width, row.height),
            ),
            |clipped| clipped.fill_text(text.clone()),
        );
    }
}

/// Where a line too long for its room loses its text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Cut {
    /// "A long na…": the end goes.
    #[default]
    End,
    /// "~/Docu…/report.pdf": the middle goes, both ends stay.
    Middle,
}

/// `content` cut to fit `max_width` px: itself when `measure` says it
/// fits, else its longest prefix (whole graphemes, trailing spaces
/// dropped) that still fits with "…" after it — "…" alone when nothing
/// does. `measure` is [`line_width`] at the caller's font and size; a
/// parameter so the search can be tested without a font system.
pub(crate) fn ellipsized(content: &str, max_width: f32, measure: impl Fn(&str) -> f32) -> String {
    cut_to_fit(content, max_width, Cut::End, measure)
}

/// [`ellipsized`] with the cut at the end or in the middle. A middle cut
/// keeps as many graphemes as fit, the extra one at the start, and drops
/// the spaces either side of "…".
pub(crate) fn cut_to_fit(
    content: &str,
    max_width: f32,
    cut: Cut,
    measure: impl Fn(&str) -> f32,
) -> String {
    match cut_range(content, max_width, cut, measure) {
        None => content.to_string(),
        Some(range) => with_ellipsis(content, range),
    }
}

/// `content` with the bytes in `range` replaced by "…".
pub(crate) fn with_ellipsis(content: &str, range: std::ops::Range<usize>) -> String {
    format!("{}…{}", &content[..range.start], &content[range.end..])
}

/// Which bytes of `content` [`cut_to_fit`] replaces with "…": `None` when
/// it fits whole (or is empty).
pub(crate) fn cut_range(
    content: &str,
    max_width: f32,
    cut: Cut,
    measure: impl Fn(&str) -> f32,
) -> Option<std::ops::Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation;

    if measure(content) <= max_width {
        return None;
    }
    // Where each grapheme starts, and the end: `bounds[k]` is the byte
    // after the first `k` graphemes.
    let bounds: Vec<usize> = content
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([content.len()])
        .collect();
    let total = bounds.len() - 1;
    if total == 0 {
        return None;
    }
    // The bytes cut when `kept` graphemes stay, spaces beside "…" dropped.
    let range = |kept: usize| {
        let (head, tail) = match cut {
            Cut::End => (kept, 0),
            Cut::Middle => (kept.div_ceil(2), kept / 2),
        };
        let start = content[..bounds[head]].trim_end().len();
        let from = bounds[total - tail];
        let end = from + (content[from..].len() - content[from..].trim_start().len());
        start..end
    };
    // The most graphemes that fit: widths only grow with them.
    let (mut low, mut high) = (0, total - 1);
    while low < high {
        let mid = (low + high).div_ceil(2);
        if measure(&with_ellipsis(content, range(mid))) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Some(match low {
        0 => 0..content.len(),
        kept => range(kept),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_fade_is_none_when_the_line_fits() {
        assert_eq!(overflow_fade(12.0, 200.0, 100.0, 28.0), None);
        // Exactly filling the available width still counts as "fits".
        assert_eq!(overflow_fade(12.0, 200.0, 188.0, 28.0), None);
    }

    #[test]
    fn overflow_fade_spans_the_last_fade_width_px_when_it_overflows() {
        assert_eq!(
            overflow_fade(12.0, 200.0, 250.0, 28.0),
            Some((172.0, 200.0))
        );
    }

    #[test]
    fn overflow_fade_clamps_to_the_line_start_on_a_very_narrow_row() {
        // The row's whole drawable width (8px) is narrower than the fade
        // itself (28px) — the fade must clamp to `text_x` rather than
        // starting before the line even begins.
        assert_eq!(overflow_fade(12.0, 20.0, 500.0, 28.0), Some((12.0, 20.0)));
    }

    #[test]
    fn overflow_fade_never_inverts_the_span_on_a_degenerate_row() {
        // `row_right` (18) is narrower than `text_x` (20) itself — a
        // config `fill_line_with_fade`'s caller should never actually
        // produce, but `start` must still clamp to `row_right` rather
        // than sit past it.
        assert_eq!(overflow_fade(20.0, 18.0, 50.0, 28.0), Some((18.0, 18.0)));
    }

    #[test]
    fn fade_width_for_scales_with_size_within_its_clamp() {
        assert_eq!(fade_width_for(10.0), 24.0); // clamped to the floor
        assert_eq!(fade_width_for(30.0), 32.0); // clamped to the ceiling
        assert!((fade_width_for(15.0) - 27.0).abs() < f32::EPSILON);
    }

    /// One px per char stands in for a font.
    #[test]
    fn a_long_line_ends_in_an_ellipsis_that_fits() {
        let measure = |s: &str| s.chars().count() as f32;
        assert_eq!(ellipsized("Hyprnux", 7.0, measure), "Hyprnux");
        assert_eq!(
            ellipsized("Hyprnux UI Showcase", 11.0, measure),
            "Hyprnux UI…"
        );
        assert_eq!(ellipsized("Hyprnux UI Showcase", 9.0, measure), "Hyprnux…");
        assert_eq!(ellipsized("Réglages", 4.0, measure), "Rég…");
        assert_eq!(ellipsized("Hyprnux", 1.0, measure), "…");
    }

    /// A cut never splits a grapheme: a family emoji (four people
    /// joined by ZWJ, seven chars) or an "é" written as "e" and a
    /// combining accent stays whole or goes whole. One px per char stands
    /// in for a font, so a cut by char would keep part of either.
    #[test]
    fn a_cut_keeps_whole_graphemes() {
        let measure = |s: &str| s.chars().count() as f32;
        let family = "👨‍👩‍👧‍👦";
        assert_eq!(ellipsized(&format!("ab{family}cd"), 5.0, measure), "ab…");
        assert_eq!(
            ellipsized(&format!("ab{family}cd"), 10.0, measure),
            format!("ab{family}…")
        );
        assert_eq!(ellipsized("Re\u{301}glages", 3.0, measure), "R…");
    }

    /// A middle cut keeps both ends, one more grapheme at the start.
    #[test]
    fn a_middle_cut_keeps_both_ends() {
        let measure = |s: &str| s.chars().count() as f32;
        let middle = |s: &str, width: f32| cut_to_fit(s, width, Cut::Middle, measure);
        assert_eq!(
            middle("~/Documents/report.pdf", 22.0),
            "~/Documents/report.pdf"
        );
        assert_eq!(middle("~/Documents/report.pdf", 10.0), "~/Doc….pdf");
        assert_eq!(middle("abcdefgh", 4.0), "ab…h");
        // The spaces either side of "…" go.
        assert_eq!(middle("one two three", 8.0), "one…hree");
        assert_eq!(middle("abcdefgh", 1.0), "…");
    }
}
