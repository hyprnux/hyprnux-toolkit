//! A slider over a useful range and a typed number field on one row: the
//! field can go past the slider's range, up to optional hard bounds.
//!
//! The caller owns a [`SliderFieldState`] (the text being typed) and runs
//! [`update`] on every [`SliderFieldEvent`]; only
//! [`SliderFieldOutcome::Changed`] carries a value to store.
//!
//! ```ignore
//! // view()
//! components::slider_with_field(&self.vibrancy, config(self.value), Message::Vibrancy, &theme)
//! // update()
//! Message::Vibrancy(event) => {
//!     if let SliderFieldOutcome::Changed(value) =
//!         slider_field_update(&mut self.vibrancy, &config(self.value), event)
//!     {
//!         self.value = value;
//!     }
//! }
//! ```
//!
//! - The slider covers `slider_range` and shows the value clamped to it: a
//!   value past its end puts the handle at that end, and the field shows the
//!   real value. Moving the slider commits at once.
//! - The field commits a typed value on Enter and when it loses the focus;
//!   nothing is committed while typing. A draft that does not parse, or lies
//!   past a hard bound, is drawn in the error state and changes nothing
//!   until it is corrected; Escape drops it and shows the value again.
//! - ↑/↓ in the field step by `step`, within the hard bounds, and commit at
//!   once.
//! - Two Tab stops (slider, then field). Disabled, both are dimmed and
//!   neither is a Tab stop.

use std::ops::RangeInclusive;
use std::rc::Rc;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Shell};
use iced::keyboard::{self, key};
use iced::widget::{container, row, text, text_input};
use iced::{Alignment, Element, Event, Length, Rectangle, Size, Vector};

use crate::internal::text_fade::line_width;
use crate::primitives::form_controls::decimal_places;
use crate::primitives::{slider_disabled, slider_with_release, NumberFormat};
use crate::theme::HyprnuxTheme;

type Paragraph = <iced::Renderer as iced::advanced::text::Renderer>::Paragraph;

/// What one [`slider_with_field`] row shows and accepts.
#[derive(Debug, Clone)]
pub struct SliderFieldConfig<'a> {
    /// The committed value. It may lie outside `slider_range`, never
    /// outside the hard bounds.
    pub value: f64,
    /// What the slider covers: the useful range.
    pub slider_range: RangeInclusive<f64>,
    /// The lowest value the field accepts; `None` = open below.
    pub hard_min: Option<f64>,
    /// The highest value the field accepts; `None` = open above.
    pub hard_max: Option<f64>,
    /// The slider's and ↑/↓'s step, and the precision values are shown and
    /// stored at (`NumberFormat::format(value, step)`).
    pub step: f64,
    /// A unit drawn after the field (e.g. `"%"`); typing it is allowed.
    pub suffix: Option<String>,
    pub format: &'a NumberFormat,
    /// The field's width; `None` measures the widest value the bounds allow.
    pub field_width: Option<f32>,
    pub disabled: bool,
}

impl SliderFieldConfig<'_> {
    /// `value` within the hard bounds.
    fn hard_clamp(&self, value: f64) -> f64 {
        let value = self.hard_min.map_or(value, |min| value.max(min));
        self.hard_max.map_or(value, |max| value.min(max))
    }

    /// `value` at the step's precision.
    fn rounded(&self, value: f64) -> f64 {
        let scale = 10f64.powi(decimal_places(self.step) as i32);
        (value * scale).round() / scale
    }

    /// The value `draft` stands for: parsed, at the step's precision, and
    /// inside the hard bounds — `None` otherwise.
    fn accept(&self, draft: &str) -> Option<f64> {
        let value = self.rounded(parse_number(draft, self.format, self.suffix.as_deref())?);
        let inside = self.hard_min.is_none_or(|min| value >= min)
            && self.hard_max.is_none_or(|max| value <= max);
        inside.then_some(value)
    }

    /// The text the field shows when nothing is being typed.
    fn shown(&self, value: f64) -> String {
        self.format.format(value, self.step)
    }
}

/// The text being typed in the field, if any. Owned by the caller next to
/// the value, changed only by [`update`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SliderFieldState {
    draft: Option<String>,
}

impl SliderFieldState {
    /// The text being typed, while there is one.
    pub fn draft(&self) -> Option<&str> {
        self.draft.as_deref()
    }
}

/// What the row reports; hand each one to [`update`].
#[derive(Debug, Clone, PartialEq)]
pub enum SliderFieldEvent {
    /// The slider moved (keyboard steps included).
    Slid(f64),
    /// A slider drag or key step ended.
    SlideReleased,
    /// The field's text changed.
    Typed(String),
    /// Enter in the field.
    Submitted,
    /// The field lost the focus (not through Escape).
    Blurred,
    /// Escape in the field.
    Cancelled,
    /// ↑ (`1`) or ↓ (`-1`) in the field.
    Stepped(i8),
}

/// What [`update`] decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliderFieldOutcome {
    None,
    /// A new value to store, always inside the hard bounds.
    Changed(f64),
    /// A slider gesture ended: for a caller that stores on release.
    Released,
}

/// The pure reducer: no I/O, see the module doc for the rules.
pub fn update(
    state: &mut SliderFieldState,
    config: &SliderFieldConfig<'_>,
    event: SliderFieldEvent,
) -> SliderFieldOutcome {
    let changed = |value: f64| {
        if value == config.value {
            SliderFieldOutcome::None
        } else {
            SliderFieldOutcome::Changed(value)
        }
    };
    match event {
        SliderFieldEvent::Slid(value) => {
            state.draft = None;
            changed(config.hard_clamp(config.rounded(value)))
        }
        SliderFieldEvent::SlideReleased => SliderFieldOutcome::Released,
        SliderFieldEvent::Typed(draft) => {
            state.draft = Some(draft);
            SliderFieldOutcome::None
        }
        SliderFieldEvent::Submitted | SliderFieldEvent::Blurred => {
            let Some(draft) = state.draft.take() else {
                return SliderFieldOutcome::None;
            };
            match config.accept(&draft) {
                Some(value) => changed(value),
                None => {
                    state.draft = Some(draft);
                    SliderFieldOutcome::None
                }
            }
        }
        SliderFieldEvent::Cancelled => {
            state.draft = None;
            SliderFieldOutcome::None
        }
        SliderFieldEvent::Stepped(direction) => {
            let base = state
                .draft
                .as_deref()
                .and_then(|draft| config.accept(draft))
                .unwrap_or(config.value);
            state.draft = None;
            let stepped = base + f64::from(direction.signum()) * config.step;
            changed(config.hard_clamp(config.rounded(stepped)))
        }
    }
}

/// The value `draft` spells in `format` ([`NumberFormat::parse`]), a
/// trailing `suffix` allowed.
fn parse_number(draft: &str, format: &NumberFormat, suffix: Option<&str>) -> Option<f64> {
    let mut draft = draft.trim();
    if let Some(suffix) = suffix.map(str::trim).filter(|suffix| !suffix.is_empty()) {
        draft = draft.strip_suffix(suffix).unwrap_or(draft);
    }
    format.parse(draft)
}

/// A slider and a number field on one row — see the module doc.
pub fn slider_with_field<'a, Message: Clone + 'a>(
    state: &SliderFieldState,
    config: SliderFieldConfig<'_>,
    on_event: impl Fn(SliderFieldEvent) -> Message + Clone + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let (low, high) = (*config.slider_range.start(), *config.slider_range.end());
    let at = config.value.clamp(low, high);
    let slider = if config.disabled {
        slider_disabled(low, high, at, theme)
    } else {
        let slid = on_event.clone();
        slider_with_release(
            low,
            high,
            at,
            config.step,
            move |value| slid(SliderFieldEvent::Slid(value)),
            Some(on_event(SliderFieldEvent::SlideReleased)),
            theme,
        )
    };

    let shown = state
        .draft
        .clone()
        .unwrap_or_else(|| config.shown(config.value));
    let invalid = state
        .draft
        .as_deref()
        .is_some_and(|draft| config.accept(draft).is_none());
    let padding = theme.spacing().xs;
    let width = config
        .field_width
        .unwrap_or_else(|| default_field_width(&config, theme) + 2.0 * padding);
    let input = text_input("", &shown)
        .font(theme.fonts().text)
        .size(theme.typography().body)
        .padding(padding)
        .width(Length::Fixed(width))
        .align_x(iced::alignment::Horizontal::Right)
        .style(theme.input_style(invalid));
    let field: Element<'a, Message> = if config.disabled {
        input.into()
    } else {
        let typed = on_event.clone();
        let stepped = on_event.clone();
        Element::new(FieldWatch {
            input: input
                .on_input(move |draft| typed(SliderFieldEvent::Typed(draft)))
                .on_submit(on_event(SliderFieldEvent::Submitted))
                .into(),
            on_blur: on_event(SliderFieldEvent::Blurred),
            on_cancel: on_event(SliderFieldEvent::Cancelled),
            on_step: Rc::new(move |direction| stepped(SliderFieldEvent::Stepped(direction))),
        })
    };
    let field = container(field).center_y(Length::Fixed(theme.sizing().input_height));

    let mut line = row![container(slider).width(Length::Fill), field]
        .spacing(theme.spacing().sm)
        .align_y(Alignment::Center);
    if let Some(suffix) = config.suffix.clone() {
        let ink = if config.disabled {
            theme.colors().text_disabled
        } else {
            theme.colors().text_secondary
        };
        line = line.push(
            text(suffix)
                .font(theme.fonts().text)
                .size(theme.typography().body)
                .style(theme.text_style(ink)),
        );
    }
    line.into()
}

/// The width the widest value the field can be asked to show needs: each
/// bound (the slider's end where a hard bound is open), with room for one
/// more digit on an open side.
fn default_field_width(config: &SliderFieldConfig<'_>, theme: &HyprnuxTheme) -> f32 {
    let (font, size) = (theme.fonts().text, theme.typography().body);
    let end = |hard: Option<f64>, slider_end: f64| match hard {
        Some(bound) => config.shown(bound),
        None => format!("{}0", config.shown(slider_end)),
    };
    let low = end(config.hard_min, *config.slider_range.start());
    let high = end(config.hard_max, *config.slider_range.end());
    line_width(&low, font, size).max(line_width(&high, font, size)) + 2.0
}

/// Wraps the field's `text_input` to report what it does not: losing the
/// focus ([`SliderFieldEvent::Blurred`]), Escape
/// ([`SliderFieldEvent::Cancelled`]), and ↑/↓ while focused
/// ([`SliderFieldEvent::Stepped`]). It reads the input's own focus before
/// and after each event: no timer, no extra state.
struct FieldWatch<'a, Message> {
    input: Element<'a, Message>,
    on_blur: Message,
    on_cancel: Message,
    on_step: Rc<dyn Fn(i8) -> Message + 'a>,
}

fn is_focused(tree: &mut Tree) -> bool {
    tree.state
        .downcast_mut::<text_input::State<Paragraph>>()
        .is_focused()
}

impl<'a, Message: Clone + 'a> Widget<Message, iced::Theme, iced::Renderer>
    for FieldWatch<'a, Message>
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.input)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.input));
    }

    fn size(&self) -> Size<Length> {
        self.input.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.input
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
        self.input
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
        let focused = is_focused(&mut tree.children[0]);
        let pressed = match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => Some(key.clone()),
            _ => None,
        };
        if focused {
            let step = match pressed {
                Some(keyboard::Key::Named(key::Named::ArrowUp)) => Some(1),
                Some(keyboard::Key::Named(key::Named::ArrowDown)) => Some(-1),
                _ => None,
            };
            if let Some(direction) = step {
                shell.publish((self.on_step)(direction));
                shell.capture_event();
                return;
            }
        }
        self.input.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if focused && !is_focused(&mut tree.children[0]) {
            let escape = matches!(pressed, Some(keyboard::Key::Named(key::Named::Escape)));
            shell.publish(if escape {
                self.on_cancel.clone()
            } else {
                self.on_blur.clone()
            });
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
        self.input.as_widget().draw(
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
        self.input.as_widget().mouse_interaction(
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
        self.input.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fr() -> NumberFormat {
        NumberFormat::new(',', Some('\u{202f}'))
    }

    fn config(format: &NumberFormat, value: f64) -> SliderFieldConfig<'_> {
        SliderFieldConfig {
            value,
            slider_range: 0.0..=1.0,
            hard_min: Some(0.0),
            hard_max: Some(3.0),
            step: 0.05,
            suffix: Some("%".into()),
            format,
            field_width: None,
            disabled: false,
        }
    }

    #[test]
    fn the_slider_commits_at_once_and_drops_a_draft() {
        let format = fr();
        let mut state = SliderFieldState::default();
        update(
            &mut state,
            &config(&format, 0.5),
            SliderFieldEvent::Typed("2".into()),
        );
        let outcome = update(
            &mut state,
            &config(&format, 0.5),
            SliderFieldEvent::Slid(0.7),
        );
        assert_eq!(outcome, SliderFieldOutcome::Changed(0.7));
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn a_slid_value_is_kept_at_the_step_precision() {
        let format = NumberFormat::default();
        let config = SliderFieldConfig {
            step: 0.1,
            ..config(&format, 0.5)
        };
        let mut state = SliderFieldState::default();
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Slid(0.1 + 0.2)),
            SliderFieldOutcome::Changed(0.3)
        );
        let at_value = SliderFieldConfig {
            value: 0.3,
            ..config
        };
        assert_eq!(
            update(&mut state, &at_value, SliderFieldEvent::Slid(0.1 + 0.2)),
            SliderFieldOutcome::None
        );
    }

    #[test]
    fn a_release_passes_through() {
        let format = fr();
        let outcome = update(
            &mut SliderFieldState::default(),
            &config(&format, 0.5),
            SliderFieldEvent::SlideReleased,
        );
        assert_eq!(outcome, SliderFieldOutcome::Released);
    }

    #[test]
    fn typing_commits_nothing_until_enter_or_blur() {
        let format = fr();
        let config = config(&format, 0.5);
        let mut state = SliderFieldState::default();
        let typed = update(&mut state, &config, SliderFieldEvent::Typed("1,5".into()));
        assert_eq!(typed, SliderFieldOutcome::None);
        assert_eq!(state.draft(), Some("1,5"));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Submitted),
            SliderFieldOutcome::Changed(1.5)
        );
        assert_eq!(state.draft(), None);

        update(&mut state, &config, SliderFieldEvent::Typed("2.25".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Blurred),
            SliderFieldOutcome::Changed(2.25)
        );
    }

    #[test]
    fn a_value_past_a_hard_bound_stays_in_error_and_changes_nothing() {
        let format = fr();
        let config = config(&format, 0.5);
        let mut state = SliderFieldState::default();
        update(&mut state, &config, SliderFieldEvent::Typed("3,5".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Submitted),
            SliderFieldOutcome::None
        );
        assert_eq!(state.draft(), Some("3,5"));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Blurred),
            SliderFieldOutcome::None
        );
        assert_eq!(state.draft(), Some("3,5"));
    }

    #[test]
    fn escape_drops_the_draft() {
        let format = fr();
        let config = config(&format, 0.5);
        let mut state = SliderFieldState::default();
        update(&mut state, &config, SliderFieldEvent::Typed("abc".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Cancelled),
            SliderFieldOutcome::None
        );
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn an_open_bound_accepts_any_finite_value() {
        let format = NumberFormat::default();
        let open = SliderFieldConfig {
            hard_max: None,
            ..config(&format, 0.5)
        };
        let mut state = SliderFieldState::default();
        update(&mut state, &open, SliderFieldEvent::Typed("12.5".into()));
        assert_eq!(
            update(&mut state, &open, SliderFieldEvent::Submitted),
            SliderFieldOutcome::Changed(12.5)
        );
    }

    #[test]
    fn arrows_step_within_the_hard_bounds_and_commit_at_once() {
        let format = fr();
        let mut state = SliderFieldState::default();
        assert_eq!(
            update(
                &mut state,
                &config(&format, 0.5),
                SliderFieldEvent::Stepped(1)
            ),
            SliderFieldOutcome::Changed(0.55)
        );
        assert_eq!(
            update(
                &mut state,
                &config(&format, 3.0),
                SliderFieldEvent::Stepped(1)
            ),
            SliderFieldOutcome::None
        );
        assert_eq!(
            update(
                &mut state,
                &config(&format, 0.0),
                SliderFieldEvent::Stepped(-1)
            ),
            SliderFieldOutcome::None
        );
    }

    #[test]
    fn an_arrow_steps_from_a_valid_draft() {
        let format = fr();
        let config = config(&format, 0.5);
        let mut state = SliderFieldState::default();
        update(&mut state, &config, SliderFieldEvent::Typed("2".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Stepped(-1)),
            SliderFieldOutcome::Changed(1.95)
        );
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn values_are_kept_at_the_step_precision() {
        let format = NumberFormat::default();
        let config = config(&format, 0.5);
        let mut state = SliderFieldState::default();
        update(&mut state, &config, SliderFieldEvent::Typed("1.234".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Submitted),
            SliderFieldOutcome::Changed(1.23)
        );
    }

    #[test]
    fn the_same_value_again_changes_nothing() {
        let format = NumberFormat::default();
        let config = config(&format, 1.5);
        let mut state = SliderFieldState::default();
        update(&mut state, &config, SliderFieldEvent::Typed("1.5".into()));
        assert_eq!(
            update(&mut state, &config, SliderFieldEvent::Submitted),
            SliderFieldOutcome::None
        );
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn parsing_reads_the_locale_and_the_suffix() {
        let format = fr();
        let parse = |text| parse_number(text, &format, Some("%"));
        assert_eq!(parse("1\u{202f}234,5"), Some(1234.5));
        assert_eq!(parse("2.5"), Some(2.5));
        assert_eq!(parse(" 12 % "), Some(12.0));
        assert_eq!(parse("\u{2212}3"), Some(-3.0));
        assert_eq!(parse("1,2,3"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("inf"), None);
    }

    #[test]
    fn a_group_dot_is_not_a_decimal_point() {
        let format = NumberFormat::new(',', Some('.'));
        assert_eq!(parse_number("1.234,5", &format, None), Some(1234.5));
    }

    /// A row 600 wide and 60 tall with its field focused by a click near
    /// its right end, at `value`.
    fn focused_row(
        format: &NumberFormat,
        value: f64,
    ) -> iced_test::Simulator<'static, SliderFieldEvent> {
        let theme = HyprnuxTheme::new(false);
        let config = SliderFieldConfig {
            suffix: None,
            ..config(format, value)
        };
        let row = slider_with_field(&SliderFieldState::default(), config, |event| event, &theme);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(600.0, 60.0),
            row,
        );
        ui.point_at(iced::Point::new(585.0, 30.0));
        let _ = ui.simulate(iced_test::simulator::click());
        ui
    }

    #[test]
    fn escape_in_the_field_cancels() {
        let format = NumberFormat::default();
        let mut ui = focused_row(&format, 0.5);
        ui.tap_key(key::Named::Escape);
        let events: Vec<_> = ui.into_messages().collect();
        assert_eq!(events, vec![SliderFieldEvent::Cancelled]);
    }

    #[test]
    fn arrows_in_the_field_step_and_nothing_else() {
        let format = NumberFormat::default();
        let mut ui = focused_row(&format, 0.5);
        ui.tap_key(key::Named::ArrowUp);
        ui.tap_key(key::Named::ArrowDown);
        let events: Vec<_> = ui.into_messages().collect();
        assert_eq!(
            events,
            vec![SliderFieldEvent::Stepped(1), SliderFieldEvent::Stepped(-1)]
        );
    }

    #[test]
    fn a_click_elsewhere_blurs_the_field() {
        let format = NumberFormat::default();
        let mut ui = focused_row(&format, 0.5);
        ui.typewrite("2");
        ui.point_at(iced::Point::new(5.0, 5.0));
        let _ = ui.simulate(iced_test::simulator::click());
        let events: Vec<_> = ui.into_messages().collect();
        assert!(events.contains(&SliderFieldEvent::Blurred), "{events:?}");
        assert!(!events.contains(&SliderFieldEvent::Cancelled), "{events:?}");
    }

    /// A value past an end of the slider's range puts the handle at that
    /// end, so a key step on the slider starts from there — not from the
    /// value the field shows.
    #[test]
    fn a_key_step_on_the_slider_starts_from_the_end_it_shows() {
        let format = NumberFormat::default();
        let theme = HyprnuxTheme::new(false);
        for (value, key, from_the_end, from_the_value) in [
            (3.5, key::Named::ArrowLeft, 1.95, 3.45),
            (-1.0, key::Named::ArrowRight, 0.05, -0.95),
        ] {
            let config = SliderFieldConfig {
                slider_range: 0.0..=2.0,
                hard_min: None,
                hard_max: None,
                suffix: None,
                ..config(&format, value)
            };
            let row =
                slider_with_field(&SliderFieldState::default(), config, |event| event, &theme);
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(600.0, 60.0),
                row,
            );
            ui.point_at(iced::Point::new(20.0, 16.0));
            let _ = ui.simulate(iced_test::simulator::click());
            ui.tap_key(key);
            let slid: Vec<f64> = ui
                .into_messages()
                .filter_map(|event| match event {
                    SliderFieldEvent::Slid(value) => Some(value),
                    _ => None,
                })
                .collect();
            let near = |target: f64| slid.iter().any(|value| (value - target).abs() < 1e-9);
            assert!(near(from_the_end), "{value}: {slid:?}");
            assert!(!near(from_the_value), "{value}: {slid:?}");
        }
    }
}
