//! Day/night resolution of [`super::ThemeMode::System`]
//! (`docs/auto-theme-daynight-plan.md`) — **not** the XDG desktop portal
//! (`org.freedesktop.appearance`'s `color-scheme` key, via iced's
//! `mundy`-backed `iced::system::{theme, theme_changes}`). On a bare
//! Hyprnux/Hyprland setup nothing ever writes to that portal (it exists for
//! guest apps under GNOME/KDE session daemons), so "Automatic" would be in
//! practice indistinguishable from a permanent "Dark" — not what the label
//! promises now that Hyprnux owns system-wide appearance. All the actual
//! computation ([`super::ThemeSchedule`], sunrise/sunset, the local-time
//! zone lookup) lives in the pure, unit-tested [`super::daynight`] module;
//! this one is purely the runtime plumbing around it.
//!
//! Both public entry points are called by four apps (showcase,
//! `hyprnux-settings`, `hyprnux-droplet-gui`, `hyprnux-assistant`):
//!
//! - [`one_shot`] computes synchronously from the current cascade
//!   (`cascade::load().theme_schedule`) + [`super::daynight::auto_location`] +
//!   [`super::daynight::evaluate`], and returns an already-resolved [`Task`] — no
//!   async wait, unlike a portal round-trip.
//! - [`system_color_scheme_subscription`] is executor-agnostic (different
//!   consumers run different iced executors — smol, tokio, the null
//!   backend): it spawns one dedicated OS thread that blocks in
//!   `libc::poll` on two Linux-specific fds: a `timerfd` armed
//!   `CLOCK_REALTIME`/`TFD_TIMER_ABSTIME` at the schedule's own next
//!   transition instant (so a transition missed during suspend fires right
//!   away on resume — see `TFD_TIMER_CANCEL_ON_SET` below), and
//!   `hyprnux_appearance`'s [`TargetsWatch`] over the cascade tiers,
//!   `palette.json` and `/etc/localtime` (folders that don't exist yet are
//!   followed down as they appear, never created). Every wake (a real
//!   transition, a config edit, a timezone change, or a clock step —
//!   `ECANCELED` from reading the timerfd after `TFD_TIMER_CANCEL_ON_SET`
//!   fires) just re-runs the same `evaluate` and emits again if the answer
//!   changed. Never a sleep loop, never `recv_timeout` (monotonic, and
//!   wrong across suspend) — the thread is parked in `poll()` the entire
//!   time between real events.

use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};

use iced::{Subscription, Task};

use super::cascade;
use super::daynight::Evaluation;
use hyprnux_appearance::appearance::scheme;
use hyprnux_appearance::file_watch::{self, TargetsWatch};

use super::daynight::ColorScheme;

/// Evaluates the current [`super::ThemeSchedule`] (from the appearance
/// cascade) now: `hyprnux_appearance`'s shared [`scheme::evaluate_daynight`]
/// (which re-reads the timezone first) at [`scheme::current_instant`]
/// (the real clock, or the QA-only `HYPRNUX_DAYNIGHT_NOW`).
fn evaluate_now() -> Evaluation {
    scheme::evaluate_daynight(&cascade::load().theme_schedule, scheme::current_instant())
}

/// One-shot fetch of the current day/night resolution, for seeding state
/// at startup without waiting on the subscription's first emission (the
/// two are complementary, not redundant — see `apply_appearance` call
/// sites in each consumer's `new()`). Synchronous — unlike a portal
/// round-trip, there is no I/O to await here beyond two cheap, already-fast
/// reads (the appearance cascade, `/etc/localtime`).
pub fn one_shot<Message: Send + 'static>(on_result: fn(ColorScheme) -> Message) -> Task<Message> {
    let scheme = evaluate_now().scheme;
    Task::done(on_result(scheme))
}

/// Subscribes to day/night transitions — fires once with the current
/// resolution, then again every time the answer actually changes (a real
/// sunrise/sunset or custom-time transition, a `themeSchedule`/`theme`
/// config edit, or a system timezone change). See this module's doc for
/// the full mechanism. Subscribe for the app's whole life, like
/// [`super::watch::subscription`]: a cancelled subscription's thread ends
/// at its next wake (a transition or a file change), not at once.
pub fn system_color_scheme_subscription() -> Subscription<ColorScheme> {
    // `Subscription::run` with a plain fn pointer keys the stream stably,
    // so it isn't torn down and restarted on every `subscription()` call —
    // same convention as `watch::subscription`.
    Subscription::run(stream)
}

fn stream() -> impl iced::futures::Stream<Item = ColorScheme> {
    iced::stream::channel(
        8,
        |mut output: iced::futures::channel::mpsc::Sender<ColorScheme>| async move {
            use iced::futures::SinkExt;

            let initial = evaluate_now().scheme;
            if output.send(initial).await.is_err() {
                return;
            }

            // The actual poll loop runs on a dedicated OS thread (see
            // `run` below), which hands each answer back through the
            // channel, the same way `watch.rs`'s thread does. This task
            // itself just parks forever.
            let mut sink = output.clone();
            std::thread::spawn(move || {
                // `false` once the subscription's receiver is gone, which
                // ends `run`'s loop and this thread with it. The send
                // blocks while the channel is full, so the last answer
                // always arrives.
                run(initial, move |scheme| {
                    iced::futures::executor::block_on(sink.send(scheme)).is_ok()
                });
            });

            std::future::pending::<()>().await;
        },
    )
}

/// The blocking side of the subscription — runs on its own OS thread,
/// emitting through `emit` only when the resolved [`ColorScheme`] actually
/// changes from `last`, and ends once `emit` reports the subscription
/// gone. It wakes on the schedule's next transition and on a change to any
/// file that can change the answer (`hyprnux_appearance`'s shared
/// [`scheme::inputs`]: the cascade tiers, `palette.json`,
/// `/etc/localtime`), followed by a [`TargetsWatch`]. A palette change only
/// re-runs the evaluation, which emits nothing when the scheme stays the
/// same.
fn run(mut last: ColorScheme, mut emit: impl FnMut(ColorScheme) -> bool) {
    let mut watch = match TargetsWatch::new(scheme::inputs()) {
        Ok(watch) => Some(watch),
        Err(error) => {
            eprintln!("hyprnux-ui: can't watch the day/night inputs: {error}");
            None
        }
    };
    loop {
        let eval = evaluate_now();
        if eval.scheme != last {
            last = eval.scheme;
            if !emit(eval.scheme) {
                return;
            }
        }
        let timer = transition_timer(eval.next_transition_unix);
        if watch.is_none() && timer.is_none() {
            // Nothing can change the answer.
            return;
        }
        wait_for_change(&mut watch, timer.as_ref());
    }
}

/// A `CLOCK_REALTIME` timerfd armed at the absolute instant `next`, or
/// `None` when there is no transition to wait for.
/// `TFD_TIMER_CANCEL_ON_SET` makes a step of the wall clock (NTP
/// correction, timezone change, suspend/resume) wake it too, so resuming
/// from suspend past a scheduled sunrise recomputes immediately rather than
/// staying stale until some unrelated event happens.
fn transition_timer(next: Option<i64>) -> Option<OwnedFd> {
    // A frozen QA instant (`HYPRNUX_DAYNIGHT_NOW`) never advances, so its
    // next transition is already in the past: arming it would fire at
    // once, forever. Only file changes wake a frozen clock. An empty
    // customTimes window has no transition at all: only a config edit can
    // change that answer.
    if std::env::var_os(scheme::DAYNIGHT_NOW_ENV).is_some() {
        return None;
    }
    let next = next?;
    // Safety: plain syscall; the returned fd is checked and owned below.
    let raw = unsafe {
        libc::timerfd_create(libc::CLOCK_REALTIME, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK)
    };
    if raw < 0 {
        return None;
    }
    // Safety: `raw` is a fresh, valid fd nobody else owns.
    let timer = unsafe { OwnedFd::from_raw_fd(raw) };
    let spec = libc::itimerspec {
        it_interval: libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        },
        it_value: libc::timespec {
            tv_sec: next as libc::time_t,
            tv_nsec: 0,
        },
    };
    // Safety: a valid fd and a live, initialized `itimerspec`; the
    // previous-value pointer may be null.
    let armed = unsafe {
        libc::timerfd_settime(
            timer.as_raw_fd(),
            libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET,
            &spec,
            std::ptr::null_mut(),
        )
    };
    (armed == 0).then_some(timer)
}

/// Blocks in `poll(2)` until the timer fires (or the clock steps) or a
/// watched file changes and the burst settles. Changes elsewhere in the
/// watched folders go back to sleep without re-evaluating. A watch that
/// fails is dropped, leaving only the timer.
fn wait_for_change(watch: &mut Option<TargetsWatch>, timer: Option<&OwnedFd>) {
    loop {
        let mut fds: Vec<libc::pollfd> = [
            watch.as_ref().map(|watch| watch.as_fd().as_raw_fd()),
            timer.map(AsRawFd::as_raw_fd),
        ]
        .into_iter()
        .flatten()
        .map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
        // Safety: `fds` is a live, correctly-sized array for the duration
        // of the call; blocks (timeout `-1`) until a real event.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if ready < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if let Some(timer) = timer {
            if fds.last().is_some_and(|fd| fd.revents != 0) {
                let mut count = [0u8; 8];
                // Safety: reads the 8-byte expiry count into a live buffer;
                // the result (a count, or `ECANCELED` on a clock step) is
                // not needed: either way the caller recomputes.
                unsafe {
                    libc::read(timer.as_raw_fd(), count.as_mut_ptr().cast(), 8);
                }
                return;
            }
        }
        let Some(files) = watch.as_mut() else {
            continue;
        };
        match files.drain() {
            Ok(true) => {
                let _ = files.settle(file_watch::COALESCE);
                return;
            }
            Ok(false) => {}
            Err(error) => {
                eprintln!("hyprnux-ui: the day/night watch stopped: {error}");
                *watch = None;
                return;
            }
        }
    }
}
