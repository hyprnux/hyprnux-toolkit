//! The slide in and out: durations, easings, and the open/close state machine.

use super::SheetStyle;
use std::time::{Duration, Instant};

/// Opening slide duration.
pub(super) const OPEN_DURATION: Duration = Duration::from_millis(220);
/// Closing slide duration (a touch faster: leaving should feel snappy).
pub(super) const CLOSE_DURATION: Duration = Duration::from_millis(180);

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub(super) fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

pub(super) fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

/// The slide's duration and easing for a direction and style: Flush keeps
/// its 220/180 ms cubics, the other styles open in 280 ms (ease-out quint)
/// and close in 200 ms (ease-in cubic).
pub(super) fn timing(style: SheetStyle, open: bool) -> (Duration, fn(f32) -> f32) {
    match (style, open) {
        (SheetStyle::Flush, true) => (OPEN_DURATION, ease_out_cubic),
        (SheetStyle::Flush, false) => (CLOSE_DURATION, ease_in_cubic),
        (_, true) => (Duration::from_millis(280), ease_out_quint),
        (_, false) => (Duration::from_millis(200), ease_in_cubic),
    }
}

/// Progress after `elapsed` of an animation from `from` toward `open`'s
/// target. Reduced motion (or a zero-length remaining trip) lands at once.
pub(super) fn progress_after(
    from: f32,
    open: bool,
    elapsed: Duration,
    reduce_motion: bool,
    style: SheetStyle,
) -> f32 {
    let target = if open { 1.0 } else { 0.0 };
    if reduce_motion {
        return target;
    }
    let (duration, ease) = timing(style, open);
    let t = elapsed.as_secs_f32() / duration.as_secs_f32();
    if t >= 1.0 {
        return target;
    }
    from + (target - from) * ease(t)
}

/// The widget's persisted animation state.
#[derive(Debug, Clone, Copy)]
pub(super) struct State {
    pub(super) progress: f32,
    /// The `open` flag this state last saw.
    pub(super) open: bool,
    /// Progress at the moment the current animation started.
    pub(super) from: f32,
    pub(super) started: Instant,
    pub(super) animating: bool,
    /// `p` reached 0 and `on_closed` has not been published yet.
    pub(super) closed_pending: bool,
    /// The sheet's first text field was focused since it last opened.
    pub(super) field_focused: bool,
}

impl State {
    /// A first frame with `open == true` starts fully open: no slide-in.
    pub(super) fn new(open: bool, now: Instant) -> Self {
        Self {
            progress: if open { 1.0 } else { 0.0 },
            open,
            from: if open { 1.0 } else { 0.0 },
            started: now,
            animating: false,
            closed_pending: false,
            field_focused: false,
        }
    }

    /// Reacts to an `open` flip only, never to anything else.
    pub(super) fn set_open(&mut self, open: bool, now: Instant, reduce_motion: bool) {
        if open == self.open {
            return;
        }
        self.open = open;
        self.from = self.progress;
        self.started = now;
        let target = if open { 1.0 } else { 0.0 };
        if reduce_motion {
            self.progress = target;
            self.animating = false;
            self.closed_pending = !open;
        } else {
            self.animating = self.progress != target;
            // Already at the target (a flip before any progress was made).
            self.closed_pending = !open && !self.animating;
        }
    }

    /// Steps an in-flight animation to `now`.
    pub(super) fn advance(&mut self, now: Instant, reduce_motion: bool, style: SheetStyle) {
        if !self.animating {
            return;
        }
        let elapsed = now.saturating_duration_since(self.started);
        self.progress = progress_after(self.from, self.open, elapsed, reduce_motion, style);
        let target = if self.open { 1.0 } else { 0.0 };
        if self.progress == target {
            self.animating = false;
            self.closed_pending = !self.open;
        }
    }

    /// Anything of the sheet still on screen or interactive.
    pub(super) fn active(&self) -> bool {
        self.open || self.progress > 0.0
    }

    pub(super) fn fully_open(&self) -> bool {
        self.progress >= 1.0
    }
}
