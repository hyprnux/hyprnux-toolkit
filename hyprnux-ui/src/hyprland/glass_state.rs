//! Whether hyprglass draws its glass behind this app's window, and a
//! subscription that says so again whenever that may have changed.
//!
//! hyprglass decides per window (the rule of hyprglass 0.9.1, the version
//! its package pins: `GlassDecoration::resolveEnabled`; re-check
//! [`glass_for`] when that version moves):
//! nothing without the plugin loaded; then the window's
//! `hyprglass_disabled` tag wins, then its `hyprglass_enabled` tag, then the
//! global `plugin:hyprglass:enabled`. Hyprland's own
//! `decoration:blur:enabled` plays no part: hyprglass blurs by itself. Any
//! read that fails counts as no glass, so a window is never left
//! near-transparent on a guess.

use std::sync::{Arc, Mutex, PoisonError};

use iced::futures::channel::mpsc::{self, Sender};
use iced::futures::{SinkExt, StreamExt};
use iced::Subscription;

use super::hyprctl;
use super::window_control::{self, Flow, WindowHandle};

const TAG_DISABLED: &str = "hyprglass_disabled";
const TAG_ENABLED: &str = "hyprglass_enabled";

/// hyprglass's rule for a window with `tags`, the plugin being loaded:
/// `hyprglass_disabled` wins, `hyprglass_enabled` overrides a global off,
/// otherwise `globally_enabled`.
fn glass_for(globally_enabled: bool, tags: &[String]) -> bool {
    if tags.iter().any(|tag| tag == TAG_DISABLED) {
        return false;
    }
    tags.iter().any(|tag| tag == TAG_ENABLED) || globally_enabled
}

/// Whether `hyprctl plugin list`'s output names the hyprglass plugin
/// (`Plugin hyprglass by …:`), not merely mentions the word.
fn lists_hyprglass(stdout: &[u8]) -> bool {
    String::from_utf8_lossy(stdout)
        .lines()
        .any(|line| line.trim_start().starts_with("Plugin hyprglass "))
}

/// `hyprctl getoption plugin:hyprglass:enabled -j`'s answer: its `bool`
/// field from hyprglass 1.1.0, where the option is a Hyprland bool; its
/// `int` field up to 1.0.0, non-zero meaning on.
fn enabled_from(stdout: &[u8]) -> Option<bool> {
    let option: serde_json::Value = serde_json::from_slice(stdout).ok()?;
    match option.get("bool") {
        Some(enabled) => enabled.as_bool(),
        None => Some(option.get("int")?.as_i64()? != 0),
    }
}

/// The stdout of a successful `hyprctl` run, `None` otherwise.
fn read<const N: usize>(args: [&str; N]) -> Option<Vec<u8>> {
    let output = hyprctl::run(args).ok()?;
    output.status.success().then_some(output.stdout)
}

/// Whether hyprglass draws glass behind `window` now; with no window (not
/// mapped yet), behind a window with no tags. `false` on any failed read of
/// the plugin list; an unreadable global switch counts as off.
pub(super) fn current(window: Option<&WindowHandle>) -> bool {
    if !read(["plugin", "list"]).is_some_and(|stdout| lists_hyprglass(&stdout)) {
        return false;
    }
    let globally_enabled = read(["getoption", "plugin:hyprglass:enabled", "-j"])
        .and_then(|stdout| enabled_from(&stdout))
        .unwrap_or(false);
    let tags = window
        .and_then(window_control::window_tags)
        .unwrap_or_default();
    glass_for(globally_enabled, &tags)
}

/// Whether hyprglass draws glass behind this app's window: said once the
/// window is mapped, then again after every config reload (the global
/// switch and the window rules that tag it can change there) — read from
/// Hyprland's event socket, no timer. `Subscription::none()` off Hyprland.
/// An app rebuilds its theme's material mode from it, as from
/// [`super::has_compositor_blur`] at start.
pub fn compositor_glass() -> Subscription<bool> {
    if window_control::event_socket_path().is_none() {
        return Subscription::none();
    }
    Subscription::run(glass_stream)
}

/// The newest answer, read by the subscription's side whenever it is woken.
type Latest = Arc<Mutex<Option<bool>>>;

fn glass_stream() -> impl iced::futures::Stream<Item = bool> {
    iced::stream::channel(1, |mut output: Sender<bool>| async move {
        let latest = Latest::default();
        // At most one wake-up waits: a full channel means one is already
        // pending, and it will read the newest value.
        let (wake, mut woken) = mpsc::channel::<()>(1);
        let written = Arc::clone(&latest);
        // Blocking socket reads: on their own thread, as
        // `window_control::events` does.
        std::thread::spawn(move || {
            follow(Mailbox {
                latest: written,
                wake,
            })
        });
        while woken.next().await.is_some() {
            let value = *latest.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(glass) = value {
                if output.send(glass).await.is_err() {
                    break;
                }
            }
        }
    })
}

/// Hands the newest answer to the subscription: writes it into `latest`,
/// then wakes the subscription's side, which reads `latest`. Never blocks,
/// and the newest value is never lost to a full channel: a full channel
/// means a wake-up is already pending, and it reads the value just written.
struct Mailbox {
    latest: Latest,
    wake: Sender<()>,
}

impl Mailbox {
    fn post(&mut self, glass: bool) -> Flow {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(glass);
        match self.wake.try_send(()) {
            Err(error) if error.is_disconnected() => Flow::Stop,
            // Woken, or a wake-up already pending: it reads the value above.
            _ => Flow::Continue,
        }
    }
}

/// Posts [`current`] for this process's window when it is mapped (now, or
/// on the `openwindow>>` that maps it) and after each `configreloaded>>`;
/// stops once the subscription is gone.
fn follow(mut mailbox: Mailbox) {
    let Some(path) = window_control::event_socket_path() else {
        return;
    };
    let pid = std::process::id();
    let mut window = window_control::resolve_by_pid(pid);
    let mut send = |window: Option<&WindowHandle>| mailbox.post(current(window));
    if window.is_some() && send(window.as_ref()) == Flow::Stop {
        return;
    }
    window_control::follow_event_socket(&path, |line| {
        if window.is_none() && line.starts_with("openwindow>>") {
            window = window_control::resolve_by_pid(pid);
            if window.is_some() {
                return send(window.as_ref());
            }
        } else if line.starts_with("configreloaded>>") {
            return send(window.as_ref());
        }
        Flow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn with_no_tag_the_global_switch_decides() {
        assert!(glass_for(true, &[]));
        assert!(!glass_for(false, &tags(&["hyprglass_theme_dark"])));
    }

    #[test]
    fn the_disabled_tag_wins_over_everything() {
        assert!(!glass_for(true, &tags(&["hyprglass_disabled"])));
        assert!(!glass_for(
            true,
            &tags(&["hyprglass_enabled", "hyprglass_disabled"])
        ));
    }

    #[test]
    fn the_enabled_tag_overrides_a_global_off() {
        assert!(glass_for(false, &tags(&["hyprglass_enabled"])));
    }

    #[test]
    fn the_plugin_list_must_name_hyprglass() {
        assert!(lists_hyprglass(
            b"Plugin hyprglass by Hyprnux:\n\tHandle: 5\nPlugin hyprnux-appmenu by Hyprnux:\n"
        ));
        assert!(!lists_hyprglass(b"Plugin hyprnux-appmenu by Hyprnux:\n"));
        assert!(!lists_hyprglass(b"no plugins loaded\n"));
        assert!(!lists_hyprglass(b"Plugin hyprglass-qt by Someone:\n"));
    }

    #[test]
    fn the_global_switch_reads_the_int_field() {
        let on = br#"{"option": "plugin:hyprglass:enabled", "int": 1, "set": false }"#;
        let off = br#"{"option": "plugin:hyprglass:enabled", "int": 0, "set": true }"#;
        assert_eq!(enabled_from(on), Some(true));
        assert_eq!(enabled_from(off), Some(false));
        assert_eq!(enabled_from(b"no such option"), None);
    }

    #[test]
    fn the_global_switch_reads_the_bool_field_of_hyprglass_1_1() {
        let on = br#"{"option": "plugin:hyprglass:enabled", "bool": true, "set": false }"#;
        let off = br#"{"option": "plugin:hyprglass:enabled", "bool": false, "set": true }"#;
        assert_eq!(enabled_from(on), Some(true));
        assert_eq!(enabled_from(off), Some(false));
    }

    #[test]
    fn the_global_switch_is_unread_with_neither_field() {
        let neither = br#"{"option": "plugin:hyprglass:enabled", "set": true }"#;
        assert_eq!(enabled_from(neither), None);
    }

    #[test]
    fn the_newest_value_survives_a_reader_that_lags() {
        let (wake, mut woken) = mpsc::channel::<()>(1);
        let latest = Latest::default();
        let mut mailbox = Mailbox {
            latest: Arc::clone(&latest),
            wake,
        };
        for glass in [true, false, true, false] {
            assert_eq!(mailbox.post(glass), Flow::Continue);
        }
        assert_eq!(*latest.lock().unwrap(), Some(false));
        let mut pending = 0;
        while let Ok(Some(())) = woken.try_next() {
            pending += 1;
        }
        assert!((1..=2).contains(&pending), "{pending} wake-ups pending");
    }

    #[test]
    fn posting_stops_once_the_subscription_is_gone() {
        let (wake, woken) = mpsc::channel::<()>(1);
        let mut mailbox = Mailbox {
            latest: Latest::default(),
            wake,
        };
        drop(woken);
        assert_eq!(mailbox.post(true), Flow::Stop);
    }
}
