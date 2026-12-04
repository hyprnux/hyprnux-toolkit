use iced::mouse;
use iced::widget::canvas::{self, Cache, Geometry, Text};
use iced::widget::text::LineHeight;
use iced::widget::Canvas;
use iced::{Color, Element, Font, Length, Point, Rectangle, Renderer, Theme};

use super::colors;
use crate::theme::HeadingEtch;

/// Canvas-rendered heading text. With an etch ([`HeadingEtch::Etched`],
/// [`HeadingEtch::Subtle`]), two layers inspired by classic macOS/iOS
/// etched text:
///   1. Inner shadow — 1px offset creating depth illusion
///   2. Body — the main text in theme-appropriate color
///
/// Without one ([`HeadingEtch::None`]), the body alone on a canvas one
/// line tall (on glass an etch reads as a faint drop shadow).
pub(crate) struct EngravedText {
    content: String,
    font_size: f32,
    font: Font,
    /// The body layer's ink.
    body: Color,
    /// The 1px etch under the body (see [`etch_color`]), `None` for flat
    /// text.
    shadow: Option<Color>,
    cache: Cache,
}

impl EngravedText {
    pub fn new(
        content: impl Into<String>,
        font_size: f32,
        font: Font,
        dark_mode: bool,
        etch: HeadingEtch,
    ) -> Self {
        let shadow = match etch {
            HeadingEtch::None => None,
            HeadingEtch::Etched => Some(etch_color(dark_mode)),
            HeadingEtch::Subtle => Some(half_strength(etch_color(dark_mode))),
        };
        Self {
            content: content.into(),
            font_size,
            font,
            body: colors::engraved_body(dark_mode),
            shadow,
            cache: Cache::default(),
        }
    }

    /// The same engraving with its body in `ink` and the etch at half
    /// strength — a dimmed (disabled) heading, same size and position.
    pub fn dimmed(
        content: impl Into<String>,
        font_size: f32,
        font: Font,
        dark_mode: bool,
        etch: HeadingEtch,
        ink: Color,
    ) -> Self {
        let plain = Self::new(content, font_size, font, dark_mode, etch);
        Self {
            body: ink,
            shadow: plain.shadow.map(half_strength),
            ..plain
        }
    }

    /// Where the text's top sits in the canvas: the etch variants keep
    /// their 2px top margin; flat text starts at the top.
    fn text_top(&self) -> f32 {
        if self.shadow.is_some() {
            2.0
        } else {
            0.0
        }
    }

    /// The text's line height: flat text takes iced's text default (1.3,
    /// what a `text` widget or an icon glyph beside the heading lays out
    /// at), so a heading's line is exactly as tall as theirs; the etch
    /// variants keep the canvas default they were drawn at.
    fn line_height(&self) -> LineHeight {
        if self.shadow.is_some() {
            Text::default().line_height
        } else {
            LineHeight::default()
        }
    }

    /// The canvas height: one line, rounded up, for flat text; the etch
    /// variants use a `font_size + 6` box, room for the margin
    /// and the 1px copy.
    fn height(&self) -> f32 {
        if self.shadow.is_some() {
            self.font_size + 6.0
        } else {
            self.line_height()
                .to_absolute(self.font_size.into())
                .0
                .ceil()
        }
    }
}

fn half_strength(color: Color) -> Color {
    Color {
        a: color.a * 0.5,
        ..color
    }
}

/// The inner-shadow layer: light hitting the bottom edge of the carved
/// groove. On dark glass the bottom edge catches light (white), on light
/// glass it casts a shadow (dark).
fn etch_color(dark_mode: bool) -> Color {
    if dark_mode {
        Color::from_rgba(1.0, 1.0, 1.0, 0.12)
    } else {
        Color::from_rgba(0.0, 0.0, 0.0, 0.18)
    }
}

impl<Message> canvas::Program<Message> for EngravedText {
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
            let base_position = Point::new(0.0, self.text_top());
            let base_text = Text {
                content: self.content.clone(),
                position: base_position,
                size: self.font_size.into(),
                line_height: self.line_height(),
                color: self.body,
                font: self.font,
                ..Text::default()
            };

            // Layer 1: Inner shadow — creates depth by simulating light hitting
            // the bottom edge of the carved groove (see `etch_color`).
            if let Some(shadow) = self.shadow {
                // font-scan-allow: font comes via `..base_text.clone()`'s spread (`self.font`), not a literal `font:` field.
                frame.fill_text(Text {
                    position: Point::new(base_position.x, base_position.y + 1.0),
                    color: shadow,
                    ..base_text.clone()
                });
            }

            // Layer 2: Body text
            frame.fill_text(base_text);
        });

        vec![geometry]
    }
}

/// Create an engraved text element at the given font size/font.
/// Used internally by text primitives for heading rendering.
pub(crate) fn engraved_text<'a, Message: 'a>(
    content: impl Into<String>,
    font_size: f32,
    font: Font,
    dark_mode: bool,
    etch: HeadingEtch,
) -> Element<'a, Message> {
    engraved_canvas(EngravedText::new(content, font_size, font, dark_mode, etch))
}

/// [`engraved_text`] dimmed to `ink` ([`EngravedText::dimmed`]) — the same
/// canvas at the same size, so a heading can switch between the two
/// without moving anything.
pub(crate) fn engraved_text_dimmed<'a, Message: 'a>(
    content: impl Into<String>,
    font_size: f32,
    font: Font,
    dark_mode: bool,
    etch: HeadingEtch,
    ink: Color,
) -> Element<'a, Message> {
    engraved_canvas(EngravedText::dimmed(
        content, font_size, font, dark_mode, etch, ink,
    ))
}

fn engraved_canvas<'a, Message: 'a>(program: EngravedText) -> Element<'a, Message> {
    let height = program.height();
    Canvas::new(program)
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .into()
}
