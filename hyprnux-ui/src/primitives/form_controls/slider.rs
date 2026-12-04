//! Sliders, enabled and disabled, with keyboard steps.

use iced::widget::slider as iced_slider;
use iced::{mouse, Element, Length, Rectangle, Renderer, Size, Theme};

use iced::advanced::widget::{self, Widget};
use iced::advanced::{layout, renderer, Layout};
use iced::keyboard::key;

use crate::components::focus::Focusable;
use crate::theme::HyprnuxTheme;

/// Themed slider for numeric range values.
/// Returns just the slider widget — caller adds label/readout around it.
///
/// Equivalent to `slider_with_release(min, max, value, step, on_change,
/// None, theme)` — kept as its own function, with this exact signature, so
/// every existing call site keeps compiling unchanged; see
/// [`slider_with_release`] for the form that also fires once a drag ends.
pub fn slider<'a, Message: Clone + 'a>(
    min: f64,
    max: f64,
    value: f64,
    step: f64,
    on_change: impl Fn(f64) -> Message + 'a,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    slider_with_release(min, max, value, step, on_change, None, theme)
}

/// [`slider`] with an optional `on_release` pass-through —
/// `iced_widget::slider::Slider::on_release`'s own message, fired once when
/// a drag ends (a plain `Option<Message>`, cloned on release, not a value
/// -carrying closure: the caller already has the last value from
/// `on_change`, which fires continuously while dragging). Settings'
/// `commitOn: "release"` sliders use this to write only once the pointer
/// comes up, rather than on every intermediate value while dragging — see
/// `primitives::stepped_slider`, which offers the same `on_release` shape.
///
/// **Keyboard focus:** wrapped in
/// `components::focus::Focusable` (Tab-reachable, `border_focus` ring on a
/// keyboard-driven focus — see that module's doc), with a per-key handler
/// ([`Focusable::on_key`]) for ←/→/↑/↓ (step by `step`, clamped to
/// `min`/`max` — see [`slider_key_step`]) and `Home`/`End` (jump to
/// `min`/`max`). `iced_widget::slider` already handles `ArrowUp`/
/// `ArrowDown` itself, but only while the pointer happens to be hovering it
/// (never `ArrowLeft`/`ArrowRight`/`Home`/`End` at all — see
/// `primitives::stepped_slider`'s own module doc, which found the same gap)
/// — `Focusable`'s own `key_handler` branch only runs when the content
/// didn't already capture the key itself
/// (`!shell.is_event_captured()`), so a focused *and* hovered slider never
/// double-steps on Up/Down; every other key (Left/Right/Home/End) reaches
/// this handler regardless of hover, since the built-in widget never
/// touches them.
///
/// A keyboard step is one press-to-release gesture, like a drag:
/// each press (auto-repeat included) fires `on_change`, and `on_release`
/// fires once when that key comes back up — even if focus moved in
/// between — so a `commitOn: release` caller (Settings' live preview)
/// ends and saves a keyboard step exactly like a mouse one. See
/// `Focusable::on_key_release`; `primitives::stepped_slider` does the same.
pub fn slider_with_release<'a, Message: Clone + 'a>(
    min: f64,
    max: f64,
    value: f64,
    step: f64,
    on_change: impl Fn(f64) -> Message + 'a,
    on_release: Option<Message>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let style = theme.slider_style();
    let on_change = std::rc::Rc::new(on_change);
    let on_change_for_widget = on_change.clone();
    let mut widget = iced_slider(min..=max, value, move |v| on_change_for_widget(v))
        .step(step)
        .style(style);
    if let Some(message) = on_release.clone() {
        widget = widget.on_release(message);
    }
    let widget = widget.width(Length::Fill);

    let ring_radius = theme.radii().pill;
    Focusable::new(widget, ring_radius, theme)
        .on_key(move |key| slider_key_step(key, min, max, value, step).map(|v| on_change(v)))
        .on_key_release(on_release)
        .into()
}

/// A visually disabled slider: the rail filled up to `value` (clamped into
/// `min..=max`) and the handle at its position, dimmed
/// ([`HyprnuxTheme::slider_disabled_style`]), inert and not a Tab stop — a
/// setting whose `enabledWhen` doesn't hold keeps showing its value. iced's
/// `Slider` requires an `on_change` and its `Status` has no `Disabled`, so this
/// is a small [`DisabledSlider`] widget that paints the same three quads
/// `iced_widget::slider`'s `draw` does, at the same size (`Length::Fill` x 16)
/// and handle offset, and reacts to nothing. `Message` needs no bound: nothing
/// is ever published.
pub fn slider_disabled<'a, Message: 'a>(
    min: f64,
    max: f64,
    value: f64,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    Element::new(DisabledSlider {
        fraction: slider_fraction(min, max, value),
        style: theme.slider_disabled_style(),
    })
}

/// Where `value` sits in `min..=max`, as `0.0..=1.0` — `0.0` for an empty or
/// inverted range (iced's own `range_start >= range_end` rule), `value`
/// clamped into the range.
pub(super) fn slider_fraction(min: f64, max: f64, value: f64) -> f32 {
    if min >= max {
        0.0
    } else {
        ((value.clamp(min, max) - min) / (max - min)) as f32
    }
}

/// The handle's x offset from the slider's left edge, for a handle
/// `handle_width` wide on a slider `width` wide — iced's own
/// `(width - handle_width) * (value - min) / (max - min)`.
pub(super) fn slider_handle_offset(width: f32, handle_width: f32, fraction: f32) -> f32 {
    (width - handle_width) * fraction
}

/// iced's own slider height (`Slider::DEFAULT_HEIGHT`), so the disabled
/// slider takes the same room as the enabled one.
const SLIDER_HEIGHT: f32 = iced_slider::Slider::<f64, ()>::DEFAULT_HEIGHT;

/// The widget behind [`slider_disabled`]: [`iced::widget::Slider`]'s visual
/// with no interaction (no `update`, default mouse interaction, no state).
/// The enabled slider is iced's own widget, which has no disabled state, so
/// this draws its look rather than sharing a renderer with it.
struct DisabledSlider {
    /// `value`'s position in the range, `0.0..=1.0` ([`slider_fraction`]).
    fraction: f32,
    style: iced::widget::slider::Style,
}

impl<Message> Widget<Message, Theme, Renderer> for DisabledSlider {
    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fixed(SLIDER_HEIGHT),
        }
    }

    fn layout(
        &mut self,
        _tree: &mut widget::Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(SLIDER_HEIGHT))
    }

    fn draw(
        &self,
        _tree: &widget::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::renderer::Renderer as _;
        use iced::widget::slider::HandleShape;

        let bounds = layout.bounds();
        let style = &self.style;

        let (handle_width, handle_height, handle_border_radius) = match style.handle.shape {
            HandleShape::Circle { radius } => (radius * 2.0, radius * 2.0, radius.into()),
            HandleShape::Rectangle {
                width,
                border_radius,
            } => (f32::from(width), bounds.height, border_radius),
        };
        let offset = slider_handle_offset(bounds.width, handle_width, self.fraction);
        let rail_y = bounds.y + bounds.height / 2.0;

        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x,
                    y: rail_y - style.rail.width / 2.0,
                    width: offset + handle_width / 2.0,
                    height: style.rail.width,
                },
                border: style.rail.border,
                ..renderer::Quad::default()
            },
            style.rail.backgrounds.0,
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + offset + handle_width / 2.0,
                    y: rail_y - style.rail.width / 2.0,
                    width: bounds.width - offset - handle_width / 2.0,
                    height: style.rail.width,
                },
                border: style.rail.border,
                ..renderer::Quad::default()
            },
            style.rail.backgrounds.1,
        );
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + offset,
                    y: rail_y - handle_height / 2.0,
                    width: handle_width,
                    height: handle_height,
                },
                border: iced::Border {
                    radius: handle_border_radius,
                    width: style.handle.border_width,
                    color: style.handle.border_color,
                },
                ..renderer::Quad::default()
            },
            style.handle.background,
        );
    }
}

/// Maps a focused [`slider_with_release`]'s keyboard press to a new value —
/// pure, so it's unit-testable without a widget. `Right`/`Up` step up by
/// `step` (clamped to `max`), `Left`/`Down` step down (clamped to `min`),
/// `Home`/`End` jump straight to `min`/`max`; any other key is `None` (the
/// caller falls through to whatever else might handle it).
pub(super) fn slider_key_step(
    key: &key::Key,
    min: f64,
    max: f64,
    value: f64,
    step: f64,
) -> Option<f64> {
    match key {
        key::Key::Named(key::Named::ArrowRight | key::Named::ArrowUp) => {
            Some((value + step).min(max))
        }
        key::Key::Named(key::Named::ArrowLeft | key::Named::ArrowDown) => {
            Some((value - step).max(min))
        }
        key::Key::Named(key::Named::Home) => Some(min),
        key::Key::Named(key::Named::End) => Some(max),
        _ => None,
    }
}
