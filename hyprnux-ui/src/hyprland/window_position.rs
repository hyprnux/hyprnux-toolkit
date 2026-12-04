//! Our window's position on screen, asked of Hyprland only when it may have
//! changed. The screencopy glass reads it on every frame it
//! prepares; one `hyprctl clients -j` per frame costs ~3 ms of a 16 ms
//! frame (12 ms at worst under load), on the render thread.
//!
//! A tiled window's answer is kept. Hyprland reports no geometry event
//! (0.56: nothing when a floating window is dragged, moved by the bar or by
//! a key), so a floating window is asked on every call, until the hyprglass
//! plugin's `hyprglass>>geometry,ADDRESS,X,Y,W,H` line, sent on every move,
//! has been seen once: from then on its answer is kept too. A
//! tiled one moves with the layout, and the layout changes with
//! an event: an open or close that reflows it, a workspace or monitor
//! change, a layer opening, a config reload. Any event on Hyprland's event
//! socket marks the kept answer stale, and so does [`invalidate`], from a
//! caller that knows of a change no event reports (the window resized,
//! our own drag, the pointer entering or leaving). A thread blocks on the
//! socket; nothing is polled. Without the socket (not Hyprland, or it
//! closed) every call asks again.
//!
//! Known gap: a tiled window swapped by key with a same-size neighbour,
//! the pointer elsewhere, moves with no event and no size change; its glass
//! keeps the old backdrop until the next event.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use super::hyprctl;

/// Whether the event thread is connected and listening.
static LISTENING: AtomicBool = AtomicBool::new(false);
/// A `hyprglass>>geometry` line came: every move of a floating window
/// sends an event, so its answer can be kept like a tiled one's.
static GEOMETRY_EVENTS: AtomicBool = AtomicBool::new(false);
/// Set by every event and by [`invalidate`]; cleared by the next lookup.
static STALE: AtomicBool = AtomicBool::new(true);
static LISTENER: OnceLock<()> = OnceLock::new();
static POSITION: Mutex<Option<Placement>> = Mutex::new(None);

/// What `hyprctl clients -j` says of our window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    at: (i32, i32),
    /// A floating window moves with no event of Hyprland's own, so its
    /// answer is kept only once the plugin's geometry events are seen.
    floating: bool,
}

/// Our window's top-left corner, in logical pixels, or `None` when Hyprland
/// does not list it. Asks `hyprctl` unless a tiled window's answer is kept
/// and fresh.
pub fn window_position() -> Option<(i32, i32)> {
    LISTENER.get_or_init(start_listener);
    cached(
        &STALE,
        LISTENING.load(Ordering::Acquire),
        GEOMETRY_EVENTS.load(Ordering::Acquire),
        &POSITION,
        query,
    )
}

/// Marks the kept position stale, for a change no event reports: the
/// window resized, our own drag, the pointer entering or leaving.
pub fn invalidate() {
    STALE.store(true, Ordering::Release);
}

/// The lookup, apart from the statics so it can be tested. `stale` is
/// cleared *before* asking, so an event landing during the query leaves it
/// set and the next call asks again. `geometry_events`: a floating
/// window's answer is kept too.
fn cached(
    stale: &AtomicBool,
    listening: bool,
    geometry_events: bool,
    kept: &Mutex<Option<Placement>>,
    query: impl FnOnce() -> Option<Placement>,
) -> Option<(i32, i32)> {
    let mut kept = kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let was_stale = stale.swap(false, Ordering::AcqRel);
    let keep = listening
        && !was_stale
        && kept.is_some_and(|placement| geometry_events || !placement.floating);
    if !keep {
        *kept = query();
    }
    kept.map(|placement| placement.at)
}

fn query() -> Option<Placement> {
    let output = hyprctl::run(["clients", "-j"]).ok()?;
    placement_of(&output.stdout, std::process::id())
}

/// The `at` and `floating` of the client whose `pid` is `pid`, out of
/// `hyprctl clients -j`.
fn placement_of(clients_json: &[u8], pid: u32) -> Option<Placement> {
    let clients: serde_json::Value = serde_json::from_slice(clients_json).ok()?;
    let client = clients
        .as_array()?
        .iter()
        .find(|client| client.get("pid").and_then(|p| p.as_u64()) == Some(u64::from(pid)))?;
    let at = client.get("at")?;
    Some(Placement {
        at: (at.get(0)?.as_i64()? as i32, at.get(1)?.as_i64()? as i32),
        // Missing means an older Hyprland: treat it as floating, never kept.
        floating: client
            .get("floating")
            .and_then(|f| f.as_bool())
            .unwrap_or(true),
    })
}

/// Connects to the event socket and starts the thread that marks the
/// position stale on each event. Connected here, before the first query,
/// so no event between the two is lost.
fn start_listener() {
    if cfg!(test) {
        return;
    }
    let Some(mut stream) = hyprctl::session_dir()
        .map(|dir| dir.join(".socket2.sock"))
        .and_then(|path| UnixStream::connect(path).ok())
    else {
        return;
    };
    LISTENING.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new()
        .name("hyprnux-ui-window-position".into())
        .spawn(move || {
            // Any event marks the answer stale; the lines are only looked
            // through for the plugin's geometry line. A fixed buffer, so a
            // long line costs nothing.
            let mut buffer = [0u8; 4096];
            let mut carry = b"\n".to_vec();
            while let Ok(n @ 1..) = stream.read(&mut buffer) {
                STALE.store(true, Ordering::Release);
                if saw_geometry_line(&mut carry, &buffer[..n]) {
                    GEOMETRY_EVENTS.store(true, Ordering::Release);
                }
            }
            // Hyprland went away: ask on every call again.
            LISTENING.store(false, Ordering::Release);
            GEOMETRY_EVENTS.store(false, Ordering::Release);
            STALE.store(true, Ordering::Release);
        });
    if spawned.is_err() {
        LISTENING.store(false, Ordering::Release);
    }
}

/// The start of the plugin's line, at the start of a line: a window title
/// holding the same words (`windowtitle>>…`) never counts.
const GEOMETRY_LINE: &[u8] = b"\nhyprglass>>geometry,";

/// Whether `chunk`, read after the bytes kept in `carry`, holds the start
/// of a `hyprglass>>geometry` line. `carry` keeps the chunk's last bytes,
/// so a line cut between two reads is still seen; it starts as `"\n"`, the
/// stream's first line being at a line start.
fn saw_geometry_line(carry: &mut Vec<u8>, chunk: &[u8]) -> bool {
    carry.extend_from_slice(chunk);
    let seen = carry
        .windows(GEOMETRY_LINE.len())
        .any(|window| window == GEOMETRY_LINE);
    let keep = GEOMETRY_LINE.len() - 1;
    if carry.len() > keep {
        carry.drain(..carry.len() - keep);
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn tiled(x: i32) -> Option<Placement> {
        Some(Placement {
            at: (x, 0),
            floating: false,
        })
    }

    #[test]
    fn a_tiled_position_is_not_asked_again_until_stale() {
        let stale = AtomicBool::new(true);
        let kept = Mutex::new(None);
        let asked = Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            tiled(asked.get())
        };
        assert_eq!(cached(&stale, true, false, &kept, ask), Some((1, 0)));
        assert_eq!(cached(&stale, true, false, &kept, ask), Some((1, 0)));
        assert_eq!(asked.get(), 1);
        stale.store(true, Ordering::Release);
        assert_eq!(cached(&stale, true, false, &kept, ask), Some((2, 0)));
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_floating_window_is_asked_every_time() {
        let stale = AtomicBool::new(true);
        let kept = Mutex::new(None);
        let asked = Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            Some(Placement {
                at: (asked.get(), 0),
                floating: true,
            })
        };
        assert_eq!(cached(&stale, true, false, &kept, ask), Some((1, 0)));
        assert_eq!(cached(&stale, true, false, &kept, ask), Some((2, 0)));
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn without_the_event_socket_every_call_asks() {
        let stale = AtomicBool::new(false);
        let kept = Mutex::new(tiled(5));
        let asked = Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            None
        };
        assert_eq!(cached(&stale, false, false, &kept, ask), None);
        assert_eq!(cached(&stale, false, false, &kept, ask), None);
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn an_event_during_the_query_keeps_the_answer_stale() {
        let stale = AtomicBool::new(true);
        let kept = Mutex::new(None);
        cached(&stale, true, false, &kept, || {
            stale.store(true, Ordering::Release);
            tiled(1)
        });
        assert!(stale.load(Ordering::Acquire));
    }

    #[test]
    fn the_placement_is_our_pids() {
        let json = br#"[{"pid": 7, "at": [10, 20], "floating": false},
            {"pid": 42, "at": [-1920, 64], "floating": false},
            {"pid": 43, "at": [0, 0]}]"#;
        assert_eq!(
            placement_of(json, 42),
            Some(Placement {
                at: (-1920, 64),
                floating: false
            })
        );
        // No `floating` field: never kept.
        assert_eq!(placement_of(json, 43).map(|p| p.floating), Some(true));
        assert_eq!(placement_of(json, 9), None);
        assert_eq!(placement_of(b"not json", 42), None);
    }

    #[test]
    fn a_floating_window_is_kept_once_geometry_events_come() {
        let stale = AtomicBool::new(true);
        let kept = Mutex::new(None);
        let asked = Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            Some(Placement {
                at: (asked.get(), 0),
                floating: true,
            })
        };
        assert_eq!(cached(&stale, true, true, &kept, ask), Some((1, 0)));
        assert_eq!(cached(&stale, true, true, &kept, ask), Some((1, 0)));
        assert_eq!(asked.get(), 1);
        // A move sends its line: stale, asked again.
        stale.store(true, Ordering::Release);
        assert_eq!(cached(&stale, true, true, &kept, ask), Some((2, 0)));
        // Without the socket, the events count for nothing.
        assert_eq!(cached(&stale, false, true, &kept, ask), Some((3, 0)));
    }

    #[test]
    fn the_geometry_line_is_seen_at_a_line_start_even_cut_between_reads() {
        let first = |chunks: &[&[u8]]| {
            let mut carry = b"\n".to_vec();
            chunks
                .iter()
                .position(|chunk| saw_geometry_line(&mut carry, chunk))
        };
        let line: &[u8] = b"hyprglass>>geometry,55d1c0a3e2f0,2400,64,1000,680\n";
        assert_eq!(first(&[line]), Some(0), "the stream's first line");
        assert_eq!(
            first(&[b"workspace>>2\n", line]),
            Some(1),
            "after another line"
        );
        assert_eq!(
            first(&[b"workspace>>2\nhyprgla", b"ss>>geome", b"try,1,2,3,4,5\n"]),
            Some(2),
            "cut in three reads"
        );
        assert_eq!(
            first(&[b"windowtitle>>55d1,hyprglass>>geometry,1,2,3,4,5\n"]),
            None,
            "a window title saying it"
        );
        assert_eq!(first(&[b"hyprglass>>geometryx\n"]), None);
        assert_eq!(
            first(&[b"activewindow>>kitty,~\n", b"openwindow>>1\n"]),
            None
        );
    }
}
