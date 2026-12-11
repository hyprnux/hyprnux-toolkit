//! The relay, seen from the launcher: which request is waiting for a choice
//! (so the shell can show the app and preselect what the person chose last
//! time), and, once the person has chosen, what they answered for "remember".
//!
//! The relay is optional. When it is not running, refuses the launcher, or
//! does not answer within a moment, the launcher carries on without an app,
//! without a preference and without "remember": a choice is still made, and
//! nothing is kept. Every call is bounded, because a call over the bus has no
//! deadline of its own and the person is waiting for a picker.
//!
//! The relay's control interface is described in `docs/screencast-relay.md`
//! and `screencast/control.rs`; version 4 is what this client reads (a relay
//! of version 3 has the same rows, and no region or workspace preference).

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use zbus::blocking::{Connection, Proxy};
use zbus::proxy::MethodFlags;

use crate::protocol::{App, Remembered};
use crate::target::asked_types;

pub const RELAY_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast";
pub const RELAY_PATH: &str = "/org/freedesktop/portal/desktop";
pub const CONTROL_INTERFACE: &str = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay";

/// A row of `PendingRequests`, signature `(sssbusssxsuu)`: app id, readable
/// name, icon, remember allowed, preference kind, output, window class,
/// readable target name, date, request, types, phase.
///
/// The preference is of kind 1 (a screen: `output` is its name), 2 (a window:
/// `class` is its class), 3 (a region: `output` is the screen's name and
/// `class` holds the rectangle as `x,y,width,height`) or 4 (a workspace: the
/// readable name is the workspace's name); kind 0 is no preference.
pub type Row = (
    String,
    String,
    String,
    bool,
    u32,
    String,
    String,
    String,
    i64,
    String,
    u32,
    u32,
);

/// The phase of a request that waits for the person's choice, where xdph shows
/// its picker.
const PHASE_CHOICE: u32 = 0;

/// The kinds of preference a row can hold.
const KIND_SCREEN: u32 = 1;
const KIND_WINDOW: u32 = 2;
const KIND_REGION: u32 = 3;
const KIND_WORKSPACE: u32 = 4;

/// The rectangle of a region preference, `x,y,width,height` in plain decimal
/// numbers, with a width and a height of at least 1. Anything else is no
/// rectangle, and the preference is not offered.
fn rect(text: &str) -> Option<[u32; 4]> {
    let mut parts = text.split(',').map(|part| {
        let plain = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse::<u32>().ok()).flatten()
    });
    let rect = [
        parts.next()??,
        parts.next()??,
        parts.next()??,
        parts.next()??,
    ];
    (parts.next().is_none() && rect[2] >= 1 && rect[3] >= 1).then_some(rect)
}

/// What the relay says about the request a picker is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// The relay's own name for the request, to give to `Answer`.
    pub request: String,
    pub app: App,
    /// Whether the person may be offered "remember" for this app.
    pub remember_allowed: bool,
    pub remembered: Option<Remembered>,
    /// The source types the app asked for, never 0: a 0 from the relay (a
    /// question with no usable mask) reads as monitors, the portal's default.
    pub types: u32,
}

/// The request a picker is for: the one that waits for a choice. The relay
/// hands the backend one `SelectSources` at a time, so there is one, and the
/// picker xdph runs is for it; the requests behind it are queued (phase 2),
/// not waiting for a choice. A `Start` in progress is not one either, nor is
/// anything a newer relay shows with a phase this client does not know.
///
/// When two or more wait for a choice (a relay that does not queue), nothing
/// says which one xdph is serving, and taking one would put another app's name
/// and preference on the card and the answer on the wrong request: none is
/// taken, and the picker goes on without an app.
pub fn the_one_waiting(rows: Vec<Row>) -> Option<Info> {
    let mut waiting = rows.into_iter().filter(|row| row.11 == PHASE_CHOICE);
    let row = waiting.next()?;
    if waiting.next().is_some() {
        return None;
    }
    let (
        _app_id,
        name,
        icon,
        remember_allowed,
        kind,
        output,
        class,
        target,
        _date,
        request,
        types,
        _phase,
    ) = row;
    let remembered = match kind {
        KIND_SCREEN if !output.is_empty() => Some(Remembered::Screen { id: output }),
        KIND_WINDOW if !class.is_empty() => Some(Remembered::Window { class }),
        KIND_REGION if !output.is_empty() => {
            rect(&class).map(|rect| Remembered::Region { output, rect })
        }
        KIND_WORKSPACE if !target.is_empty() => Some(Remembered::Workspace { name: target }),
        _ => None,
    };
    Some(Info {
        request,
        app: App { name, icon },
        remember_allowed,
        remembered,
        types: asked_types(types),
    })
}

/// What the launcher needs from the relay. A trait so the flow can be tried
/// without a bus.
pub trait Relay {
    /// The rows of `PendingRequests`, the oldest first.
    fn pending(&self) -> Result<Vec<Row>, String>;
    /// `Answer(request, remember)`; an error when the relay refused it (taken
    /// already, finished, unknown, or a caller that is not allowed).
    fn answer(&self, request: &str, remember: bool) -> Result<(), String>;
}

/// Runs `work` on a thread and waits `within` for it. `None` when it did not
/// finish in time; the thread is left to end on its own.
fn bounded<T: Send + 'static>(
    within: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(within).ok()
}

/// The relay on the session bus.
pub struct Bus {
    connection: Connection,
    within: Duration,
}

impl Bus {
    /// Connects to the session bus and checks that the relay is running, so
    /// that asking never makes the bus start it. The error says why there is
    /// no relay to ask.
    pub fn connect(within: Duration) -> Result<Self, String> {
        let connected = bounded(within, || -> Result<Connection, String> {
            let connection = Connection::session().map_err(|e| format!("no session bus ({e})"))?;
            let reply = connection
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &(RELAY_NAME,),
                )
                .map_err(|e| format!("the bus did not say whether the relay runs ({e})"))?;
            let owned = reply.body().deserialize::<bool>();
            match owned {
                Ok(true) => Ok(connection),
                Ok(false) => Err("the relay is not running".to_string()),
                Err(e) => Err(format!("unreadable answer of the bus ({e})")),
            }
        });
        match connected {
            Some(Ok(connection)) => Ok(Self { connection, within }),
            Some(Err(why)) => Err(why),
            None => Err("the session bus did not answer in time".to_string()),
        }
    }
}

/// A proxy on the relay's control interface.
fn control_proxy(connection: &Connection) -> Result<Proxy<'static>, String> {
    Proxy::new(connection, RELAY_NAME, RELAY_PATH, CONTROL_INTERFACE).map_err(|e| e.to_string())
}

impl Relay for Bus {
    // Every call below carries `NoAutoStart`. `connect` found the relay
    // running, but it may have gone since, and a call to its name must then
    // fail, not make the bus start a relay for a picker to talk to.
    fn pending(&self) -> Result<Vec<Row>, String> {
        let connection = self.connection.clone();
        bounded(self.within, move || {
            control_proxy(&connection)?
                .call_with_flags::<_, _, Vec<Row>>(
                    "PendingRequests",
                    MethodFlags::NoAutoStart.into(),
                    &(),
                )
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "the relay sent no reply".to_string())
        })
        .unwrap_or_else(|| Err("no answer in time".to_string()))
    }

    fn answer(&self, request: &str, remember: bool) -> Result<(), String> {
        let connection = self.connection.clone();
        let request = request.to_string();
        bounded(self.within, move || {
            control_proxy(&connection)?
                .call_with_flags::<_, _, ()>(
                    "Answer",
                    MethodFlags::NoAutoStart.into(),
                    &(request.as_str(), remember),
                )
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|| Err("no answer in time".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, phase: u32, request: &str) -> Row {
        (
            format!("org.example.{name}"),
            name.to_string(),
            format!("{name}-icon"),
            true,
            0,
            String::new(),
            String::new(),
            String::new(),
            0,
            request.to_string(),
            3,
            phase,
        )
    }

    #[test]
    fn the_request_that_waits_for_a_choice_is_the_one_and_the_queued_are_not() {
        let rows = vec![
            row("Started", 1, "r1"),
            row("First", 0, "r2"),
            row("Queued", 2, "r3"),
        ];
        let info = the_one_waiting(rows).unwrap();
        assert_eq!(info.request, "r2");
        assert_eq!(
            info.app,
            App {
                name: "First".to_string(),
                icon: "First-icon".to_string()
            }
        );
        assert!(info.remember_allowed);
        assert_eq!(info.types, 3);
        assert_eq!(info.remembered, None);
    }

    #[test]
    fn a_zero_from_the_relay_reads_as_monitors_and_any_other_mask_is_kept() {
        for (from_the_relay, read) in [(0, 1), (1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (7, 7)] {
            let mut waiting = row("A", 0, "r1");
            waiting.10 = from_the_relay;
            let info = the_one_waiting(vec![waiting]).unwrap();
            assert_eq!(info.types, read, "{from_the_relay}");
        }
    }

    #[test]
    fn with_two_requests_in_the_choice_phase_none_is_taken() {
        // A relay that does not queue: nothing says which one xdph serves.
        let rows = vec![row("First", 0, "r1"), row("Second", 0, "r2")];
        assert_eq!(the_one_waiting(rows), None);
        let rows = vec![
            row("Started", 1, "r1"),
            row("First", 0, "r2"),
            row("Second", 0, "r3"),
        ];
        assert_eq!(the_one_waiting(rows), None);
    }

    #[test]
    fn no_request_waits_when_there_is_none_or_all_are_started_or_queued() {
        assert_eq!(the_one_waiting(Vec::new()), None);
        assert_eq!(
            the_one_waiting(vec![row("A", 1, "r1"), row("B", 1, "r2")]),
            None
        );
        assert_eq!(
            the_one_waiting(vec![row("A", 2, "r1"), row("B", 2, "r2")]),
            None
        );
        // A phase this client does not know is not a request that waits.
        assert_eq!(the_one_waiting(vec![row("A", 7, "r1")]), None);
    }

    #[test]
    fn a_preference_is_a_screen_or_a_window_with_something_to_say() {
        let mut screen = row("A", 0, "r1");
        screen.4 = 1;
        screen.5 = "DP-2".to_string();
        assert_eq!(
            the_one_waiting(vec![screen.clone()]).unwrap().remembered,
            Some(Remembered::Screen {
                id: "DP-2".to_string()
            })
        );
        let mut window = row("A", 0, "r1");
        window.4 = 2;
        window.6 = "firefox".to_string();
        assert_eq!(
            the_one_waiting(vec![window.clone()]).unwrap().remembered,
            Some(Remembered::Window {
                class: "firefox".to_string()
            })
        );
        // A kind that names nothing, and a kind nobody knows.
        screen.5.clear();
        window.6.clear();
        let mut odd = row("A", 0, "r1");
        odd.4 = 9;
        odd.5 = "DP-2".to_string();
        for row in [screen, window, odd] {
            assert_eq!(the_one_waiting(vec![row]).unwrap().remembered, None);
        }
    }

    #[test]
    fn a_region_preference_is_a_screen_and_a_rectangle() {
        let mut region = row("A", 0, "r1");
        region.4 = 3;
        region.5 = "DP-2".to_string();
        region.6 = "10,20,300,200".to_string();
        region.7 = "DP-2 300x200+10+20".to_string();
        assert_eq!(
            the_one_waiting(vec![region.clone()]).unwrap().remembered,
            Some(Remembered::Region {
                output: "DP-2".to_string(),
                rect: [10, 20, 300, 200]
            })
        );
        // No screen, or a rectangle that does not read: nothing to offer.
        let mut no_screen = region.clone();
        no_screen.5.clear();
        assert_eq!(the_one_waiting(vec![no_screen]).unwrap().remembered, None);
        for bad in [
            "",
            "10,20,300",
            "10,20,300,200,1",
            "10,20,300,",
            ",20,300,200",
            "10,20,0,200",
            "10,20,300,0",
            "-1,20,300,200",
            "+1,20,300,200",
            "10, 20,300,200",
            "010,20,300,200x",
            "10,20,300,4294967296",
            "a,b,c,d",
            "10;20;300;200",
        ] {
            let mut row = region.clone();
            row.6 = bad.to_string();
            assert_eq!(
                the_one_waiting(vec![row]).unwrap().remembered,
                None,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_workspace_preference_is_a_name() {
        let mut workspace = row("A", 0, "r1");
        workspace.4 = 4;
        workspace.7 = "web".to_string();
        assert_eq!(
            the_one_waiting(vec![workspace.clone()]).unwrap().remembered,
            Some(Remembered::Workspace {
                name: "web".to_string()
            })
        );
        // The name is what a workspace is found by: without one, nothing.
        workspace.7.clear();
        workspace.5 = "DP-2".to_string();
        assert_eq!(the_one_waiting(vec![workspace]).unwrap().remembered, None);
    }

    #[test]
    fn an_app_the_relay_keeps_nothing_for_is_not_offered_remember() {
        let mut no = row("A", 0, "r1");
        no.3 = false;
        assert!(!the_one_waiting(vec![no]).unwrap().remember_allowed);
    }
}
