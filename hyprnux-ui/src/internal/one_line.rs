//! A line of text cut with "…" to the width it is given, measured once per
//! width. `text_fade::ellipsized` shapes the text, and a cut line
//! more than once, on every call; a grid of cards re-lays out every frame
//! while a spinner runs, so the cut is kept in the widget's tree state and
//! taken again only when its text, width, font or size change (so a theme
//! or text-scale change re-measures by itself). No timer, nothing global.
//! The public face is `primitives::text_ellipsis`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, renderer, Clipboard, Shell};
use iced::widget::text::{LineHeight, Wrapping};
use iced::{Color, Element, Event, Font, Length, Rectangle, Size};

use crate::internal::text_fade::{cut_to_fit, line_width, Cut};

/// `content` on one line, `height` px tall and as wide as it is given, cut
/// with "…" to that width.
pub(crate) fn one_line<'a, Message: 'a>(
    content: String,
    size: f32,
    font: Font,
    line_height: f32,
    ink: Color,
    height: f32,
) -> Element<'a, Message> {
    Element::new(OneLine {
        line: Line {
            content,
            size,
            font,
            line_height,
            ink,
            cut: Cut::End,
        },
        height,
        width: Length::Fill,
        max: f32::INFINITY,
        shown: None,
    })
}

/// [`one_line`] as wide as its text, but never wider than `max`: cut with
/// "…" past it (`components::source_badge`'s label).
pub(crate) fn one_line_up_to<'a, Message: 'a>(
    content: String,
    size: f32,
    font: Font,
    line_height: f32,
    ink: Color,
    max: f32,
) -> Element<'a, Message> {
    Element::new(OneLine {
        line: Line {
            content,
            size,
            font,
            line_height,
            ink,
            cut: Cut::End,
        },
        height: (size * line_height).ceil(),
        width: Length::Shrink,
        max,
        shown: None,
    })
}

/// A line as `primitives::text_ellipsis` builds it: `width` as given (as
/// wide as the text, up to the room, for `Shrink`), cut at `cut`.
pub(crate) fn one_line_with<'a, Message: 'a>(
    content: String,
    size: f32,
    font: Font,
    line_height: f32,
    ink: Color,
    cut: Cut,
    width: Length,
) -> Element<'a, Message> {
    Element::new(OneLine {
        line: Line {
            content,
            size,
            font,
            line_height,
            ink,
            cut,
        },
        height: (size * line_height).ceil(),
        width,
        max: f32::INFINITY,
        shown: None,
    })
}

/// Whether a line was cut, as [`one_line`] reports it to
/// [`Operation::custom`] (`primitives::text_ellipsis`'s tooltip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WasCut(pub(crate) bool);

#[derive(Clone)]
struct Line {
    content: String,
    size: f32,
    font: Font,
    line_height: f32,
    ink: Color,
    cut: Cut,
}

impl Line {
    fn widget<'a, Message: 'a>(&self, cut: String) -> Element<'a, Message> {
        let ink = self.ink;
        iced::widget::text(cut)
            .size(self.size)
            .font(self.font)
            .line_height(LineHeight::Relative(self.line_height))
            .wrapping(Wrapping::None)
            .style(move |_theme: &iced::Theme| iced::widget::text::Style { color: Some(ink) })
            .into()
    }
}

struct OneLine<'a, Message> {
    line: Line,
    height: f32,
    /// `Shrink`: as wide as the text, up to the room; else the room.
    width: Length,
    /// The widest it gets, whatever the room.
    max: f32,
    /// Built in `layout`, once the width is known.
    shown: Option<Element<'a, Message>>,
}

/// What the kept cut was taken for.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    content: String,
    width: f32,
    size: f32,
    font: Font,
    cut: Cut,
}

#[derive(Default)]
struct State {
    cut: Option<(Key, String)>,
}

impl State {
    /// Whether the kept cut lost some text.
    fn was_cut(&self) -> bool {
        self.cut
            .as_ref()
            .is_some_and(|(key, cut)| *cut != key.content)
    }
}

impl State {
    /// The cut for `line` at `width`, from the kept one when it matches.
    fn cut(&mut self, line: &Line, width: f32) -> String {
        let key = Key {
            content: line.content.clone(),
            width,
            size: line.size,
            font: line.font,
            cut: line.cut,
        };
        if let Some((kept, cut)) = &self.cut {
            if *kept == key {
                return cut.clone();
            }
        }
        let cut = cut_to_fit(&line.content, width, line.cut, |text| {
            line_width(text, line.font, line.size)
        });
        self.cut = Some((key, cut.clone()));
        cut
    }
}

impl<'a, Message: 'a> Widget<Message, iced::Theme, iced::Renderer> for OneLine<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn diff(&self, _tree: &mut Tree) {
        // The child is built in `layout`, and diffed there.
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let limits = limits.width(self.size().width).height(self.height);
        let room = self.max.min(limits.max().width);
        let cut = tree.state.downcast_mut::<State>().cut(&self.line, room);
        let shown = self.shown.insert(self.line.widget(cut));
        tree.diff_children(std::slice::from_ref(shown));
        let node = shown
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &limits.loose());
        let width = match self.width {
            Length::Shrink => node.size().width.min(room),
            _ => room,
        };
        let size = Size::new(width, self.height);
        let top = (size.height - node.size().height).max(0.0) / 2.0;
        layout::Node::with_children(size, vec![node.move_to(iced::Point::new(0.0, top))])
    }

    /// The whole text, cut or not, and whether it was cut.
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        // font-scan-allow: `Operation::text`, the text handed to operations, not a text widget.
        operation.text(None, layout.bounds(), &self.line.content);
        let mut was_cut = WasCut(tree.state.downcast_ref::<State>().was_cut());
        operation.custom(None, layout.bounds(), &mut was_cut);
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        _event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        _shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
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
        if let (Some(shown), Some(child)) = (&self.shown, layout.children().next()) {
            shown.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                child,
                cursor,
                viewport,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::text_fade::ellipsized;

    fn line(content: &str, size: f32) -> Line {
        Line {
            content: content.into(),
            size,
            font: Font::DEFAULT,
            line_height: 1.3,
            ink: Color::BLACK,
            cut: Cut::End,
        }
    }

    /// The per-frame text work of a 500-card grid, measured both ways in
    /// one run, so machine load cancels out: every slot cut again
    /// (`ellipsized`, uncached) against the kept cuts.
    /// `cargo test --release -- --ignored --nocapture cut_cost`.
    #[test]
    #[ignore = "measurement"]
    fn cut_cost_of_500_cards_per_frame() {
        crate::fonts::load_vendored_for_tests();
        let slots: Vec<(Line, f32)> = (0..500)
            .flat_map(|n| {
                [
                    (line(&format!("Firefox {n}"), 14.0), 600.0),
                    (
                        line("A fast, private web browser from Mozilla", 12.0),
                        480.0,
                    ),
                    (line("Flathub", 11.0), 120.0),
                    (line("12 MB", 11.0), 120.0),
                ]
            })
            .collect();
        let frames = 20;
        let start = std::time::Instant::now();
        for _ in 0..frames {
            for (line, width) in &slots {
                std::hint::black_box(ellipsized(&line.content, *width, |text| {
                    line_width(text, line.font, line.size)
                }));
            }
        }
        let before = start.elapsed() / frames;
        let mut states: Vec<State> = slots.iter().map(|_| State::default()).collect();
        for ((line, width), state) in slots.iter().zip(&mut states) {
            state.cut(line, *width);
        }
        let start = std::time::Instant::now();
        for _ in 0..frames {
            for ((line, width), state) in slots.iter().zip(&mut states) {
                std::hint::black_box(state.cut(line, *width));
            }
        }
        let after = start.elapsed() / frames;
        eprintln!("2000 one-line slots per frame: {before:?} cut each frame, {after:?} kept");
    }

    /// The kept cut is reused only for the same text, width, font and size.
    #[test]
    fn the_cut_is_kept_until_its_key_changes() {
        crate::fonts::load_vendored_for_tests();
        let mut state = State::default();
        let long = line("A word processor with everything you need", 14.0);
        let narrow = state.cut(&long, 80.0);
        assert!(narrow.ends_with('…'), "{narrow}");
        let kept = state.cut.clone().unwrap().0;
        assert_eq!(state.cut(&long, 80.0), narrow);
        assert_eq!(state.cut.clone().unwrap().0, kept);
        assert_eq!(state.cut(&long, 2000.0), long.content);
        let bigger = line("A word processor with everything you need", 22.0);
        assert_ne!(state.cut(&bigger, 80.0), narrow);
    }

    /// A middle cut is taken again, not the kept end cut.
    #[test]
    fn a_new_cut_place_cuts_again() {
        crate::fonts::load_vendored_for_tests();
        let mut state = State::default();
        let path = line("~/Documents/Projects/hyprnux/report.pdf", 14.0);
        let end = state.cut(&path, 120.0);
        let middle = state.cut(
            &Line {
                cut: Cut::Middle,
                ..path.clone()
            },
            120.0,
        );
        assert!(end.ends_with('…'), "{end}");
        assert!(
            middle.starts_with("~/") && middle.ends_with(".pdf"),
            "{middle}"
        );
    }
}
