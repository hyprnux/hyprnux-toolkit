use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use iced::mouse;
use iced::widget::shader::{self, Action};
use iced::{Event, Point, Rectangle};

use super::config::LiquidGlassConfig;
use super::primitive::GlassPrimitive;

/// Interaction phase for animated transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InteractionPhase {
    Idle,
    Hover,
    Active,
}

/// Persistent state for the glass shader widget.
/// Tracks cursor position, interaction phase, and animation progress.
#[derive(Debug)]
pub(crate) struct GlassState {
    pub cursor_position: Option<Point>,
    pub phase: InteractionPhase,
    pub prev_phase: InteractionPhase,
    pub animation_progress: f32,
    pub last_tick: Instant,
    /// Raised by the primitive while its screencopy capture is pending,
    /// so `update` asks for the frames it needs.
    pub capturing: Arc<AtomicBool>,
    /// Frames still to ask for after an event: a scroll from one key press
    /// moves the bubble during a frame whose `update` has already run, and
    /// `capturing` is raised only in that frame's `prepare`, too late to
    /// ask for the next one. These cover the settle wait.
    pub frames_after_event: u8,
}

impl Default for GlassState {
    fn default() -> Self {
        Self {
            cursor_position: None,
            phase: InteractionPhase::Idle,
            prev_phase: InteractionPhase::Idle,
            animation_progress: 1.0,
            last_tick: Instant::now(),
            capturing: Arc::default(),
            frames_after_event: 0,
        }
    }
}

/// The shader::Program implementation for liquid glass surfaces.
pub(crate) struct GlassProgram {
    pub idle_config: LiquidGlassConfig,
    pub hover_config: LiquidGlassConfig,
    pub active_config: LiquidGlassConfig,
    /// Duration of hover transitions in milliseconds
    pub hover_duration_ms: u64,
    /// Duration of active transitions in milliseconds
    pub active_duration_ms: u64,
}

impl GlassProgram {
    pub fn new(
        base_config: LiquidGlassConfig,
        hover_duration_ms: u64,
        active_duration_ms: u64,
    ) -> Self {
        Self {
            idle_config: base_config.idle(),
            hover_config: base_config.hover(),
            active_config: base_config.active(),
            hover_duration_ms,
            active_duration_ms,
        }
    }

    fn target_config(&self, phase: InteractionPhase) -> &LiquidGlassConfig {
        match phase {
            InteractionPhase::Idle => &self.idle_config,
            InteractionPhase::Hover => &self.hover_config,
            InteractionPhase::Active => &self.active_config,
        }
    }

    fn transition_duration_ms(&self, phase: InteractionPhase) -> u64 {
        match phase {
            InteractionPhase::Idle => self.hover_duration_ms,
            InteractionPhase::Hover => self.hover_duration_ms,
            InteractionPhase::Active => self.active_duration_ms,
        }
    }

    /// Compute the interpolated config based on animation state.
    fn current_config(&self, state: &GlassState) -> LiquidGlassConfig {
        if state.animation_progress >= 1.0 {
            *self.target_config(state.phase)
        } else {
            let from = self.target_config(state.prev_phase);
            let to = self.target_config(state.phase);
            // Ease-out cubic for smooth deceleration
            let t = 1.0 - (1.0 - state.animation_progress).powi(3);
            from.lerp(to, t)
        }
    }
}

impl<Message> shader::Program<Message> for GlassProgram {
    type State = GlassState;
    type Primitive = GlassPrimitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let now = Instant::now();

        // The window moved with no Hyprland event: the pointer comes
        // back after a compositor drag (Super+drag), or leaves because the
        // window slid from under it (a same-size swap by key).
        if let Event::Mouse(mouse::Event::CursorEntered | mouse::Event::CursorLeft) = event {
            crate::hyprland::invalidate_window_position();
        }

        // Advance animation
        if state.animation_progress < 1.0 {
            let dt_ms = now.duration_since(state.last_tick).as_millis() as f32;
            let duration = self.transition_duration_ms(state.phase) as f32;
            if duration > 0.0 {
                state.animation_progress = (state.animation_progress + dt_ms / duration).min(1.0);
            } else {
                state.animation_progress = 1.0;
            }
        }
        state.last_tick = now;

        // Track cursor position (normalized to widget bounds)
        if let mouse::Cursor::Available(pos) = cursor {
            if bounds.contains(pos) {
                state.cursor_position = Some(Point::new(
                    (pos.x - bounds.x) / bounds.width,
                    (pos.y - bounds.y) / bounds.height,
                ));
            } else {
                state.cursor_position = None;
            }
        } else {
            state.cursor_position = None;
        }

        // Detect phase changes from events (only when cursor_reactive)
        let new_phase = if !self.idle_config.cursor_reactive {
            None
        } else {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    if state.cursor_position.is_some() {
                        Some(InteractionPhase::Active)
                    } else {
                        None
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    if state.cursor_position.is_some() {
                        Some(InteractionPhase::Hover)
                    } else {
                        Some(InteractionPhase::Idle)
                    }
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    if state.cursor_position.is_some() && state.phase == InteractionPhase::Idle {
                        Some(InteractionPhase::Hover)
                    } else if state.cursor_position.is_none()
                        && state.phase != InteractionPhase::Idle
                    {
                        Some(InteractionPhase::Idle)
                    } else {
                        None
                    }
                }
                Event::Mouse(mouse::Event::CursorLeft) => {
                    if state.phase != InteractionPhase::Idle {
                        Some(InteractionPhase::Idle)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };

        if let Some(phase) = new_phase {
            if phase != state.phase {
                state.prev_phase = state.phase;
                state.phase = phase;
                state.animation_progress = 0.0;
            }
        }

        // After any event but a frame, enough frames for a capture the
        // event may start to settle.
        if matches!(
            event,
            Event::Window(iced::window::Event::RedrawRequested(_))
        ) {
            state.frames_after_event = state.frames_after_event.saturating_sub(1);
        } else {
            state.frames_after_event = super::pipeline::SETTLE_FRAMES + 1;
        }

        // Request redraw while animating, while cursor is tracked (for
        // reactive specular), until a pending capture is done, or for the
        // frames after an event.
        if state.animation_progress < 1.0
            || state.cursor_position.is_some()
            || state.capturing.load(Ordering::Acquire)
            || state.frames_after_event > 0
        {
            Some(Action::request_redraw())
        } else {
            None
        }
    }

    fn draw(
        &self,
        state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        let config = self.current_config(state);
        let (cx, cy) = state
            .cursor_position
            .map(|p| (p.x, p.y))
            .unwrap_or((0.5, 0.0));

        GlassPrimitive {
            config,
            cursor_x: cx,
            cursor_y: cy,
            capturing: Arc::clone(&state.capturing),
        }
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        mouse::Interaction::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::keyboard;

    fn frame() -> Event {
        Event::Window(iced::window::Event::RedrawRequested(Instant::now()))
    }

    /// One key press (a scroll from Back or Tab) is followed by
    /// enough frames for the capture it starts to settle, then by none.
    #[test]
    fn one_event_asks_for_the_settle_frames_then_stops() {
        let program = GlassProgram::new(LiquidGlassConfig::standard_dark(), 0, 0);
        let mut state = GlassState::default();
        let bounds = Rectangle::new(Point::ORIGIN, iced::Size::new(200.0, 64.0));
        let update = |event: &Event, state: &mut GlassState| {
            shader::Program::<()>::update(
                &program,
                state,
                event,
                bounds,
                mouse::Cursor::Unavailable,
            )
            .is_some()
        };
        assert!(!update(&frame(), &mut state), "idle: no frame asked");
        let key = Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::ArrowDown),
            modified_key: keyboard::Key::Named(keyboard::key::Named::ArrowDown),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        });
        assert!(update(&key, &mut state));
        let asked = (0..10).take_while(|_| update(&frame(), &mut state)).count();
        assert_eq!(asked, usize::from(super::super::pipeline::SETTLE_FRAMES));
        // A pending capture keeps the frames coming on its own.
        state.capturing.store(true, Ordering::Release);
        assert!(update(&frame(), &mut state));
    }
}
