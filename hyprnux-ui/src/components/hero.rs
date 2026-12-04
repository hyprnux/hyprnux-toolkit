//! A banner of a few featured slides: a picture with its title on
//! a readable panel, and with several slides arrows on the sides and dots
//! below.
//!
//! ```ignore
//! components::hero(slides, state.current, Message::ShowSlide, phase, &theme)
//! ```
//!
//! The caller owns which slide shows. Nothing advances by itself: there is
//! no timer, only the arrows and the dots move. The text never sits on the
//! picture itself but on a `Regular` panel, so its contrast does not
//! depend on the picture. The dots are one Tab stop that Left and Right
//! move, like a radio group; each arrow is a button; a slide's `action`
//! keeps its own stop. A new slide slides in; with reduce motion it cuts.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::key;
use iced::widget::{button, column, container, row, text, Space, Stack};
use iced::{window, Background, Border, Element, Event, Length, Rectangle, Size, Vector};

use crate::components::focus::{FocusProbe, Focusable};
use crate::components::remote_image::{
    remote_image, ImageFit, RemoteImageOptions, RemoteImageState,
};
use crate::icons::IconName;
use crate::primitives::{icon_button_disabled, icon_button_with_badge_id, IconBadge};
use crate::theme::{Elevation, FontRole, HyprnuxTheme, SurfaceLevel};

/// Width over height of a slide's picture.
pub const HERO_ASPECT_RATIO: f32 = 21.0 / 9.0;

/// The arrows' ids, which [`KeepFocus`] moves the focus to. They only need
/// to be unique within one hero: it looks for them in its own content.
const PREVIOUS: &str = "hyprnux-hero-previous";
const NEXT: &str = "hyprnux-hero-next";

/// One slide.
pub struct HeroSlide<'a, Message> {
    pub image: RemoteImageState,
    pub title: String,
    pub subtitle: Option<String>,
    /// A control on the panel, such as a "See app" button.
    pub action: Option<Element<'a, Message>>,
}

/// The strings the hero shows by itself. `position` is the dots' tooltip,
/// with `{current}` and `{total}` replaced ("Slide 2 of 4").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroLabels {
    pub previous: String,
    pub next: String,
    pub position: String,
}

impl Default for HeroLabels {
    fn default() -> Self {
        Self {
            previous: "Previous".to_string(),
            next: "Next".to_string(),
            position: "Slide {current} of {total}".to_string(),
        }
    }
}

impl HeroLabels {
    fn position(&self, current: usize, total: usize) -> String {
        self.position
            .replace("{current}", &current.to_string())
            .replace("{total}", &total.to_string())
    }
}

/// The hero on slide `current` (held to the last one); `on_select` asks
/// for another. `phase` drives a loading picture's skeleton.
pub fn hero<'a, Message: Clone + 'a>(
    slides: Vec<HeroSlide<'a, Message>>,
    current: usize,
    on_select: impl Fn(usize) -> Message,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    hero_with_labels(
        slides,
        current,
        on_select,
        phase,
        &HeroLabels::default(),
        theme,
    )
}

/// [`hero`] with the caller's translated [`HeroLabels`].
pub fn hero_with_labels<'a, Message: Clone + 'a>(
    slides: Vec<HeroSlide<'a, Message>>,
    current: usize,
    on_select: impl Fn(usize) -> Message,
    phase: f32,
    labels: &HeroLabels,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let total = slides.len();
    if total == 0 {
        return Space::new().into();
    }
    let current = current.min(total - 1);
    let views: Vec<Element<'a, Message>> = slides
        .into_iter()
        .map(|slide| slide_view(slide, phase, theme))
        .collect();
    let carousel = Element::new(Carousel {
        slides: views,
        current,
        reduce_motion: theme.reduce_motion(),
        duration: Duration::from_millis(theme.motion().duration_slow_ms),
    });
    if total == 1 {
        return carousel;
    }

    let selects: Vec<Message> = (0..total).map(&on_select).collect();
    let arrow = |name: IconName, id: &'static str, to: Option<usize>, tip: &str| {
        let control = match to {
            Some(index) => icon_button_with_badge_id(
                name,
                IconBadge::None,
                selects[index].clone(),
                iced::widget::Id::new(id),
                theme,
            ),
            None => icon_button_disabled(name, theme),
        };
        crate::components::tooltip::tooltip(
            control,
            tip.to_string(),
            crate::components::tooltip::TooltipPosition::Top,
            theme,
        )
    };
    let previous = arrow(
        IconName::CaretLeft,
        PREVIOUS,
        step(current, total, Direction::Previous),
        &labels.previous,
    );
    let next = arrow(
        IconName::CaretRight,
        NEXT,
        step(current, total, Direction::Next),
        &labels.next,
    );
    let middle = row![previous, container(carousel).width(Length::Fill), next]
        .spacing(theme.spacing().sm)
        .align_y(iced::Alignment::Center);
    let dots = crate::components::tooltip::tooltip(
        dots(current, selects, theme),
        labels.position(current + 1, total),
        crate::components::tooltip::TooltipPosition::Bottom,
        theme,
    );
    let controls = column![middle, container(dots).center_x(Length::Fill)]
        .spacing(theme.spacing().sm)
        .into();
    Element::new(KeepFocus {
        content: controls,
        at_first: current == 0,
        at_last: current + 1 == total,
    })
}

/// Keeps the keyboard focus in the hero when the arrow holding it turns
/// off: Next on reaching the last slide, Previous on the first. The arrow
/// still enabled takes it, so the next Tab goes on from the hero instead
/// of the top of the page. A focus that left on its own (Tab, a click
/// elsewhere) is left alone: only a Tab stop that went away moves it.
struct KeepFocus<'a, Message> {
    /// The arrows' row, then the dots.
    content: Element<'a, Message>,
    at_first: bool,
    at_last: bool,
}

/// What [`KeepFocus`] saw last: whether a widget inside had focus, and how
/// many Tab stops there were.
#[derive(Debug, Clone, Copy, Default)]
struct Held {
    focused: bool,
    stops: usize,
}

/// Counts the Tab stops of a subtree.
#[derive(Default)]
struct CountStops(usize);

impl Operation for CountStops {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn focusable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        _bounds: Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        self.0 += 1;
    }
}

impl<Message> KeepFocus<'_, Message> {
    /// Whether a widget inside has focus, and how many Tab stops there are.
    fn look(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer) -> Held {
        let mut probe = FocusProbe::default();
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut probe);
        let mut count = CountStops::default();
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, &mut count);
        Held {
            focused: probe.focused,
            stops: count.0,
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for KeepFocus<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        // Focus moves on a key or a click, and a rebuilt tree is first seen
        // on the next frame; a pointer moving changes nothing.
        let watched = matches!(
            event,
            Event::Keyboard(_)
                | Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Window(window::Event::RedrawRequested(_))
        );
        if !watched {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            return;
        }
        let before = *tree.state.downcast_ref::<Held>();
        let now = self.look(&mut tree.children[0], layout, renderer);
        if before.focused && !now.focused && now.stops < before.stops {
            let target = if self.at_last {
                Some(PREVIOUS)
            } else if self.at_first {
                Some(NEXT)
            } else {
                None
            };
            if let Some(target) = target {
                self.content.as_widget_mut().operate(
                    &mut tree.children[0],
                    layout,
                    renderer,
                    &mut iced::advanced::widget::operation::focusable::focus(
                        iced::widget::Id::new(target),
                    ),
                );
                shell.request_redraw();
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let after = self.look(&mut tree.children[0], layout, renderer);
        *tree.state.downcast_mut::<Held>() = after;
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

/// A slide: the picture, and its text on a panel over the picture's
/// bottom edge.
fn slide_view<'a, Message: Clone + 'a>(
    slide: HeroSlide<'a, Message>,
    phase: f32,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let picture = remote_image(
        &slide.image,
        RemoteImageOptions {
            aspect_ratio: HERO_ASPECT_RATIO,
            fit: ImageFit::Cover,
            ..Default::default()
        },
        phase,
        theme,
    );
    let mut words = column![text(slide.title)
        .font(theme.font_at_weight(FontRole::Text, theme.typography().weights.semibold))
        .size(theme.typography().heading_large)
        .style(theme.text_style(theme.text_primary()))]
    .spacing(theme.spacing().xs);
    if let Some(subtitle) = slide.subtitle {
        words = words.push(
            text(subtitle)
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(theme.text_secondary())),
        );
    }
    let mut body = column![words].spacing(theme.spacing().md);
    if let Some(action) = slide.action {
        body = body.push(action);
    }
    let panel = container(body)
        .padding(theme.spacing().md)
        .style(theme.surface_style(SurfaceLevel::Regular, Elevation::Raised));

    // The panel's own size, at most three quarters of the reading width,
    // inset from the picture's bottom-left corner.
    let panel = container(panel.max_width(theme.sizing().reading_width * 0.75))
        .padding(theme.spacing().md)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_bottom(Length::Fill);
    Stack::new().push(picture).push(panel).into()
}

/// The dots: one Tab stop, Left and Right step, a click picks one. The
/// current one is a longer accent pill.
fn dots<'a, Message: Clone + 'a>(
    current: usize,
    selects: Vec<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let size = theme.spacing().sm;
    let accent = theme.colors().accent;
    let quiet = theme.text_tertiary();
    let pills = selects.iter().enumerate().map(|(index, select)| {
        let shown = index == current;
        let pill = container(Space::new())
            .width(if shown { size * 3.0 } else { size })
            .height(size)
            .style(move |_| container::Style {
                background: Some(Background::Color(if shown { accent } else { quiet })),
                border: Border {
                    radius: (size / 2.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        button(pill)
            .padding(theme.spacing().xs)
            .style(|_, _| button::Style::default())
            .on_press(select.clone())
            .into()
    });
    let total = selects.len();
    Focusable::new(
        row(pills).align_y(iced::Alignment::Center),
        theme.radii().pill,
        theme,
    )
    .ring_around_child(current)
    .on_key(move |key| {
        let direction = match key {
            key::Key::Named(key::Named::ArrowLeft) => Direction::Previous,
            key::Key::Named(key::Named::ArrowRight) => Direction::Next,
            _ => return None,
        };
        step(current, total, direction).map(|index| selects[index].clone())
    })
    .into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Previous,
    Next,
}

/// The slide one step from `current`, or `None` at either end: nothing
/// wraps.
fn step(current: usize, total: usize, direction: Direction) -> Option<usize> {
    match direction {
        Direction::Previous => current.checked_sub(1),
        Direction::Next => (current + 1 < total).then_some(current + 1),
    }
}

/// Where the strip of slides stands `elapsed` into a slide from `from` to
/// `target` (in slides, ease-out cubic), or at `target` once `duration` is
/// over or with reduce motion.
fn position_after(
    from: f32,
    target: f32,
    elapsed: Duration,
    duration: Duration,
    reduce_motion: bool,
) -> f32 {
    if reduce_motion || duration.is_zero() {
        return target;
    }
    let t = elapsed.as_secs_f32() / duration.as_secs_f32();
    if t >= 1.0 {
        return target;
    }
    let eased = 1.0 - (1.0 - t).powi(3);
    from + (target - from) * eased
}

/// Every slide at the strip's width and its own height, the strip as tall
/// as the tallest so the page never moves; drawn side by side from where
/// the strip stands. Only the current slide takes events and focus, and
/// only once it has slid in.
struct Carousel<'a, Message> {
    slides: Vec<Element<'a, Message>>,
    current: usize,
    reduce_motion: bool,
    duration: Duration,
}

#[derive(Debug, Clone, Copy)]
struct State {
    /// Where the strip stands, in slides.
    position: f32,
    from: f32,
    /// The slide it is going to.
    target: usize,
    started: Option<Instant>,
}

impl State {
    fn moving(&self) -> bool {
        self.position != self.target as f32
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Carousel<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            position: self.current as f32,
            from: self.current as f32,
            target: self.current,
            started: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        self.slides.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.slides);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max = limits.max();
        let width = if max.width.is_finite() {
            max.width
        } else {
            0.0
        };
        let slide_limits = layout::Limits::new(Size::ZERO, Size::new(width, max.height));
        let nodes: Vec<layout::Node> = self
            .slides
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(slide, tree)| slide.as_widget_mut().layout(tree, renderer, &slide_limits))
            .collect();
        let height = nodes
            .iter()
            .map(|node| node.size().height)
            .fold(0.0, f32::max);
        layout::Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let current = self.current;
        let Some(slide_layout) = layout.children().nth(current) else {
            return;
        };
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.slides[current].as_widget_mut().operate(
                &mut tree.children[current],
                slide_layout,
                renderer,
                operation,
            );
        });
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
        let current = self.current;
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if state.target != current {
                state.from = state.position;
                state.target = current;
                state.started = Some(*now);
            }
            if state.moving() {
                let elapsed = state.started.map_or(Duration::ZERO, |started| {
                    now.saturating_duration_since(started)
                });
                state.position = position_after(
                    state.from,
                    current as f32,
                    elapsed,
                    self.duration,
                    self.reduce_motion,
                );
                if state.moving() {
                    shell.request_redraw();
                }
            }
        }
        // A slide sliding by is only a picture.
        let cursor = if state.moving() {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        if let Some(slide_layout) = layout.children().nth(current) {
            self.slides[current].as_widget_mut().update(
                &mut tree.children[current],
                event,
                slide_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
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
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let width = bounds.width;
        let position = state.position;
        renderer.with_layer(bounds, |renderer| {
            for (index, ((slide, tree), slide_layout)) in self
                .slides
                .iter()
                .zip(&tree.children)
                .zip(layout.children())
                .enumerate()
            {
                let offset = index as f32 - position;
                if offset.abs() >= 1.0 {
                    continue;
                }
                let cursor = if index == self.current && !state.moving() {
                    cursor
                } else {
                    mouse::Cursor::Unavailable
                };
                renderer.with_translation(Vector::new(offset * width, 0.0), |renderer| {
                    slide.as_widget().draw(
                        tree,
                        renderer,
                        theme,
                        style,
                        slide_layout,
                        cursor,
                        viewport,
                    );
                });
            }
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().moving() {
            return mouse::Interaction::default();
        }
        layout
            .children()
            .nth(self.current)
            .map(|slide_layout| {
                self.slides[self.current].as_widget().mouse_interaction(
                    &tree.children[self.current],
                    slide_layout,
                    cursor,
                    viewport,
                    renderer,
                )
            })
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        if tree.state.downcast_ref::<State>().moving() {
            return None;
        }
        let current = self.current;
        let slide_layout = layout.children().nth(current)?;
        self.slides[current].as_widget_mut().overlay(
            &mut tree.children[current],
            slide_layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::test_support::{renderer, Stops};

    #[test]
    fn a_step_stops_at_either_end() {
        assert_eq!(step(0, 3, Direction::Previous), None);
        assert_eq!(step(0, 3, Direction::Next), Some(1));
        assert_eq!(step(2, 3, Direction::Next), None);
        assert_eq!(step(2, 3, Direction::Previous), Some(1));
    }

    #[test]
    fn a_slide_eases_in_and_cuts_with_reduce_motion() {
        let duration = Duration::from_millis(400);
        let at = |ms: u64, reduce: bool| {
            position_after(1.0, 3.0, Duration::from_millis(ms), duration, reduce)
        };
        assert_eq!(at(0, false), 1.0);
        let half = at(200, false);
        assert!(half > 2.0 && half < 3.0, "ease-out is past halfway: {half}");
        assert_eq!(at(400, false), 3.0);
        assert_eq!(at(0, true), 3.0);
    }

    #[test]
    fn the_position_fills_its_template() {
        let labels = HeroLabels {
            position: "Diapositive {current} sur {total}".into(),
            ..Default::default()
        };
        assert_eq!(labels.position(2, 4), "Diapositive 2 sur 4");
    }

    /// One slide: no arrows, no dots, so nothing to Tab to but the slide's
    /// own action. On the middle of three: each arrow and the dots, one
    /// stop for all three dots; on the first, the disabled Previous is
    /// skipped.
    #[test]
    fn the_dots_are_one_tab_stop_and_only_with_several_slides() {
        let theme = HyprnuxTheme::new(true);
        let renderer = renderer();
        let slide = |title: &str| HeroSlide::<'_, usize> {
            image: RemoteImageState::Loading,
            title: title.to_string(),
            subtitle: None,
            action: None,
        };
        let stops = |slides: Vec<HeroSlide<'static, usize>>, current: usize| {
            let mut hero: Element<'_, usize> = hero(slides, current, |index| index, 0.0, &theme);
            let mut tree = Tree::new(&hero);
            let node = hero.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, Size::new(900.0, 900.0)),
            );
            let mut count = Stops(0);
            hero.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &renderer, &mut count);
            count.0
        };
        let three = || vec![slide("One"), slide("Two"), slide("Three")];
        assert_eq!(stops(vec![slide("One")], 0), 0);
        assert_eq!(stops(three(), 1), 3);
        assert_eq!(stops(three(), 0), 2);
    }

    /// Slides with a "See app" button each, so the arrows are not at a
    /// fixed rank among the Tab stops.
    fn slides_with_actions() -> Vec<HeroSlide<'static, usize>> {
        (0..3)
            .map(|n| HeroSlide::<'static, usize> {
                image: RemoteImageState::Loading,
                title: format!("Slide {n}"),
                subtitle: None,
                action: Some(crate::primitives::button(
                    "See app",
                    crate::theme::ButtonVariant::Primary,
                    99,
                    &HyprnuxTheme::new(true),
                )),
            })
            .collect()
    }

    /// Lays `hero` out and sends it one frame, as iced does after a rebuild.
    fn frame(hero: &mut Element<'_, usize>, tree: &mut Tree) -> layout::Node {
        let renderer = renderer();
        let limits = layout::Limits::new(Size::ZERO, Size::new(900.0, 900.0));
        hero.as_widget().diff(tree);
        let node = hero.as_widget_mut().layout(tree, &renderer, &limits);
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        hero.as_widget_mut().update(
            tree,
            &Event::Window(window::Event::RedrawRequested(Instant::now())),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &Rectangle::with_size(Size::new(900.0, 900.0)),
        );
        node
    }

    /// The id of the focused Tab stop, `Some(None)` for one without an id.
    fn focused_id(
        hero: &mut Element<'_, usize>,
        tree: &mut Tree,
        node: &layout::Node,
    ) -> Option<Option<iced::widget::Id>> {
        let mut which = FocusedId(None);
        hero.as_widget_mut()
            .operate(tree, Layout::new(node), &renderer(), &mut which);
        which.0
    }

    /// Focuses the arrow `from_arrow` on slide `from`, then shows slide
    /// `to`; returns what has the focus after the next frame.
    fn after_step(
        from: usize,
        from_arrow: &'static str,
        to: usize,
    ) -> Option<Option<iced::widget::Id>> {
        let theme = HyprnuxTheme::new(true);
        let mut before: Element<'_, usize> = hero(slides_with_actions(), from, |n| n, 0.0, &theme);
        let mut tree = Tree::new(&before);
        let node = frame(&mut before, &mut tree);
        before.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer(),
            &mut iced::advanced::widget::operation::focusable::focus(iced::widget::Id::new(
                from_arrow,
            )),
        );
        frame(&mut before, &mut tree);
        let mut after: Element<'_, usize> = hero(slides_with_actions(), to, |n| n, 0.0, &theme);
        let node = frame(&mut after, &mut tree);
        focused_id(&mut after, &mut tree, &node)
    }

    /// Keyboard on Next at slide 2 of 3: Enter shows the last slide, Next
    /// turns off, and the focus goes to Previous instead of leaving the
    /// hero; the same for Previous on the first slide. Each slide's own
    /// button sits between the arrows, so only their ids find them.
    #[test]
    fn the_focus_goes_to_the_other_arrow_when_its_own_turns_off() {
        assert_eq!(
            after_step(1, NEXT, 2),
            Some(Some(iced::widget::Id::new(PREVIOUS)))
        );
        assert_eq!(
            after_step(1, PREVIOUS, 0),
            Some(Some(iced::widget::Id::new(NEXT)))
        );
    }

    /// Tab away from the hero (nothing inside focused, the stops
    /// unchanged), and nothing pulls the focus back.
    #[test]
    fn a_focus_that_left_the_hero_is_left_alone() {
        let theme = HyprnuxTheme::new(true);
        let mut at_2: Element<'_, usize> = hero(slides_with_actions(), 2, |n| n, 0.0, &theme);
        let mut tree = Tree::new(&at_2);
        let node = frame(&mut at_2, &mut tree);
        at_2.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer(),
            &mut iced::advanced::widget::operation::focusable::focus(iced::widget::Id::new(
                PREVIOUS,
            )),
        );
        frame(&mut at_2, &mut tree);
        at_2.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer(),
            &mut crate::components::focus::UnfocusAll,
        );
        let node = frame(&mut at_2, &mut tree);
        assert_eq!(focused_id(&mut at_2, &mut tree, &node), None);
    }

    /// Notes the id of the focused Tab stop.
    struct FocusedId(Option<Option<iced::widget::Id>>);

    impl Operation for FocusedId {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn focusable(
            &mut self,
            id: Option<&iced::widget::Id>,
            _bounds: Rectangle,
            state: &mut dyn iced::advanced::widget::operation::Focusable,
        ) {
            if state.is_focused() && self.0.is_none() {
                self.0 = Some(id.cloned());
            }
        }
    }
}
