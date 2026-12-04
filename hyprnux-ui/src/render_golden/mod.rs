//! Rendering goldens: a component laid out and drawn headless, in the
//! software renderer, written down as text a test compares with a frozen
//! copy. What it writes, in order:
//!
//! - `layout`: every layout node's bounds, nested as the tree is, in
//!   window coordinates;
//! - `operations`: what an operation sees: each text with its bounds, each
//!   one-line text's cut state (`cut=true` when it shows "…"), each Tab
//!   stop;
//! - `drawn`: per layer, each quad (bounds, fill, border, shadow), each
//!   text (its lines as shown, wrapped or cut, its position, ink, font
//!   family, weight and size), each path and image.
//!
//! Colours are written in 8-bit hex and lengths to two decimals, so the
//! text changes when a pixel would. The crate's own goldens live under
//! `tests/golden/render/` (this module's tests); another crate's tests
//! reach this recorder with the `test-support` feature.

use std::fmt::Write as _;

use iced::advanced::graphics::text::{font_system, Text};
use iced::advanced::layout::{Layout, Limits};
use iced::advanced::text::Paragraph as _;
use iced::advanced::widget::{operation::Focusable, Operation, Tree};
use iced::advanced::{mouse, renderer};
use iced::{Background, Color, Element, Font, Pixels, Point, Rectangle, Size, Transformation};

use crate::theme::HyprnuxTheme;

#[cfg(test)]
mod tests;

/// The software renderer, default font at 14 px: no GPU, no window.
pub fn renderer() -> iced::Renderer {
    iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(Font::DEFAULT, Pixels(14.0)))
}

/// Loads the crate's vendored faces (every DM Sans face, JetBrains Mono)
/// and the Phosphor icon font into iced's font system, so a measure never
/// depends on the fonts of the machine running the test. Safe to repeat.
pub fn load_fonts() {
    let mut system = font_system()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for bytes in crate::fonts::EMBEDDED {
        system.load_font(std::borrow::Cow::Borrowed(bytes));
    }
    system.load_font(std::borrow::Cow::Borrowed(
        crate::icons::PHOSPHOR_FONT_BYTES,
    ));
}

/// `element` laid out in `room` (from zero up to that size) and drawn with
/// `theme`, no pointer: the text described in the module doc. Loads the
/// fonts first ([`load_fonts`]).
pub fn record<Message>(
    mut element: Element<'_, Message>,
    room: Size,
    theme: &HyprnuxTheme,
) -> String {
    load_fonts();
    let mut renderer = renderer();
    let mut tree = Tree::new(&element);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &Limits::new(Size::ZERO, room));

    let mut out = String::new();
    let _ = writeln!(out, "room {}", size(room));
    out.push_str("layout\n");
    write_node(&mut out, Layout::new(&node), 1);

    let mut seen = Seen::default();
    element
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut seen);
    out.push_str("operations\n");
    for line in &seen.lines {
        let _ = writeln!(out, "  {line}");
    }

    element.as_widget().draw(
        &tree,
        &mut renderer,
        &theme.iced_theme(),
        &renderer::Style {
            text_color: theme.colors().text_primary,
        },
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(room),
    );
    out.push_str("drawn\n");
    let iced::Renderer::Secondary(software) = &mut renderer else {
        unreachable!("the recorder draws with the software renderer");
    };
    for (index, layer) in software.layers().iter().enumerate() {
        let _ = writeln!(out, "  layer {index} clip {}", rect(layer.bounds));
        for (quad, background) in &layer.quads {
            let _ = writeln!(out, "    {}", quad_line(quad, background));
        }
        for item in &layer.text {
            let transformation = item.transformation();
            for text in item.as_slice() {
                let _ = writeln!(out, "    {}", text_line(text, transformation));
            }
        }
        for item in &layer.primitives {
            let transformation = item.transformation();
            for primitive in item.as_slice() {
                let bounds = primitive.visible_bounds() * transformation;
                let paint = match primitive {
                    iced_tiny_skia::Primitive::Fill { paint, .. } => {
                        format!("fill {:?}", paint.shader)
                    }
                    iced_tiny_skia::Primitive::Stroke { paint, .. } => {
                        format!("stroke {:?}", paint.shader)
                    }
                };
                let _ = writeln!(out, "    path {} {paint}", rect(bounds));
            }
        }
        for image in &layer.images {
            let _ = writeln!(out, "    image {}", rect(image.bounds()));
        }
    }
    out
}

/// One node per line, indented by depth, with its window bounds.
fn write_node(out: &mut String, layout: Layout<'_>, depth: usize) {
    let _ = writeln!(out, "{}{}", "  ".repeat(depth), rect(layout.bounds()));
    for child in layout.children() {
        write_node(out, child, depth + 1);
    }
}

/// What the recorder's operation saw, one line per fact, in tree order.
#[derive(Default)]
struct Seen {
    lines: Vec<String>,
}

impl Operation for Seen {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _state: &mut dyn Focusable,
    ) {
        self.lines.push(format!("tab stop {}", rect(bounds)));
    }

    // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
    fn text(&mut self, _id: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
        self.lines.push(format!("text {text:?} {}", rect(bounds)));
    }

    fn custom(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(crate::internal::one_line::WasCut(cut)) = state.downcast_ref() {
            self.lines
                .push(format!("one line cut={cut} {}", rect(bounds)));
        }
    }
}

fn quad_line(quad: &iced::advanced::renderer::Quad, background: &Background) -> String {
    let fill = match background {
        Background::Color(color) => hex(*color),
        Background::Gradient(gradient) => format!("{gradient:?}"),
    };
    let mut line = format!("quad {} fill {fill}", rect(quad.bounds));
    let border = quad.border;
    if border.width > 0.0 && border.color.a > 0.0 {
        let _ = write!(line, " border {} {}", num(border.width), hex(border.color));
    }
    let radius: [f32; 4] = border.radius.into();
    if radius.iter().any(|r| *r != 0.0) {
        let radius: Vec<String> = radius.iter().map(|r| num(*r)).collect();
        let _ = write!(line, " radius {}", radius.join(","));
    }
    let shadow = quad.shadow;
    if shadow.color.a > 0.0 && (shadow.blur_radius > 0.0 || shadow.offset != iced::Vector::ZERO) {
        let _ = write!(
            line,
            " shadow {} {},{} blur {}",
            hex(shadow.color),
            num(shadow.offset.x),
            num(shadow.offset.y),
            num(shadow.blur_radius)
        );
    }
    line
}

fn text_line(text: &Text, outer: Transformation) -> String {
    match text {
        Text::Paragraph {
            paragraph,
            position,
            color,
            transformation,
            ..
        } => {
            let at = point(*position * *transformation * outer);
            match paragraph.upgrade() {
                Some(paragraph) => {
                    let lines: Vec<String> = paragraph
                        .buffer()
                        .layout_runs()
                        .map(|run| match (run.glyphs.first(), run.glyphs.last()) {
                            (Some(first), Some(last)) => {
                                let (start, end) =
                                    (first.start.min(last.start), first.end.max(last.end));
                                format!("{:?}", &run.text[start..end])
                            }
                            _ => "\"\"".to_string(),
                        })
                        .collect();
                    format!(
                        "text [{}] at {at} ink {} {} size {} min {}",
                        lines.join(", "),
                        hex(*color),
                        font(paragraph.font()),
                        num(paragraph.size().0),
                        size(paragraph.min_bounds())
                    )
                }
                None => format!("text (gone) at {at} ink {}", hex(*color)),
            }
        }
        Text::Cached {
            content,
            bounds,
            color,
            size: text_size,
            font: face,
            ..
        } => format!(
            "text {content:?} in {} ink {} {} size {}",
            rect(*bounds * outer),
            hex(*color),
            font(*face),
            num(text_size.0)
        ),
        Text::Editor {
            position, color, ..
        } => format!("editor at {} ink {}", point(*position * outer), hex(*color)),
        Text::Raw { raw, .. } => {
            format!("raw text at {} ink {}", point(raw.position), hex(raw.color))
        }
    }
}

/// A font as `<family> <weight>`, `italic` after it when slanted.
fn font(font: Font) -> String {
    let family = match font.family {
        iced::font::Family::Name(name) => name.to_string(),
        other => format!("{other:?}"),
    };
    let mut line = format!("font {family:?} {:?}", font.weight);
    if font.style != iced::font::Style::Normal {
        let _ = write!(line, " {:?}", font.style);
    }
    line
}

/// `#rrggbbaa`, each channel rounded to 8 bits.
fn hex(color: Color) -> String {
    let [r, g, b, a] = color.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

/// A length to two decimals, trailing zeros dropped, never `-0`.
fn num(value: f32) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "-0" | "" => "0".to_string(),
        text => text.to_string(),
    }
}

fn point(point: Point) -> String {
    format!("{},{}", num(point.x), num(point.y))
}

fn size(size: Size) -> String {
    format!("{}x{}", num(size.width), num(size.height))
}

fn rect(rect: Rectangle) -> String {
    format!("{} {}", point(rect.position()), size(rect.size()))
}
