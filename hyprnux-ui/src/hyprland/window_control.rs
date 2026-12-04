//! Real Hyprland window-control dispatch for the chrome cluster
//! (`components::window_chrome::ChromeAction`).
//!
//! ## Platform fact — verified against a live Hyprland v0.56.2 session
//!
//! Hyprland can read its configuration through the **Lua config
//! provider** (`hyprland.lua` + `hyprland/*.lua`) instead of the classic
//! `hyprland.conf` text format. That matters here because the two providers parse
//! `hyprctl dispatch` differently:
//!
//! - The classic form, `hyprctl dispatch <name> <args>` (optionally with
//!   a trailing `,address:0x…` selector for the dispatchers that accept
//!   one), is what a classic-config session expects.
//! - Under the Lua provider, that same classic-form string is silently
//!   **re-parsed as Lua** and does nothing observable — there is no error,
//!   no dispatch, just silence. The working form there is
//!   `hyprctl repl "return hl.dispatch(hl.dsp.window.<fn>({window=<selector>, ...}))"`.
//!
//! [`backend`] tells the two apart the same way this was verified live:
//! `hyprctl repl "return 1"` succeeds (prints `1`) only under the Lua
//! provider; a classic-config session has no `repl` verb wired to a Lua
//! runtime and fails or errors instead.
//!
//! The exact `hl.dsp.window` function names/argument shapes used below
//! were read directly out of Hyprland's own source
//! (`src/config/lua/bindings/LuaBindingsDispatchers.cpp`,
//! `hlWindowFloat`/`hlWindowPin`/`hlWindowFullscreen`/`hlWindowClose`),
//! not guessed from documentation or executed speculatively — names one
//! might expect (`toggle_floating`, `set_fullscreen`) don't exist;
//! the real functions are `float`/`pin`/`fullscreen`/`close`, each
//! optionally taking `window = "address:0x…"` (the same selector syntax
//! `Desktop::viewState()->query().selector(...)` uses everywhere else in
//! Hyprland) plus an `action = "toggle"|"enable"|"disable"` field for the
//! two-state ones. Unlike the **classic** `fullscreen` dispatcher (which
//! takes no window selector at all — hence the
//! "focus-then-fullscreen" two-step for that backend only), the Lua
//! `fullscreen` dispatcher accepts `window` directly, so
//! [`DispatchBackend::LuaRepl`] never needs the focus step.
//!
//! `hyprctl clients -j` gives `address` (bare hex, no `address:` prefix),
//! `floating`/`pinned` (bool) and `fullscreen` (int, `0` = none) —
//! verified against a running client, matching
//! `hyprland::get_window_position`'s existing PID-matching approach
//! (kept there unchanged for its own liquid-glass-positioning caller;
//! this module supersedes it only for chrome-dispatch purposes).
//!
//! [`backend`]: crate::hyprland::window_control::backend

use std::io::{BufRead, BufReader};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc::Sender;
use iced::futures::channel::oneshot;
use iced::{Subscription, Task};

use hyprnux_appearance::file_watch::{TargetsWatch, COALESCE};

use super::hyprctl;
use crate::components::window_chrome::{ChromeAction, ChromeState};

/// Which `hyprctl` dispatch dialect this process's Hyprland session
/// speaks. Detected via [`backend`]: Hyprland's first answer is kept for
/// the life of the process, dispatches never re-probe it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchBackend {
    /// A Lua config provider (`hl.dispatch(hl.dsp....)` via `hyprctl
    /// repl`). Detected when `hyprctl repl "return 1"` prints `1`.
    LuaRepl,
    /// The classic `hyprctl dispatch <name> <args>` line.
    Classic,
}

/// Where the probe stands: Hyprland answered (kept for good), or nothing
/// answered yet (no socket, `hyprctl` failed to start or outlived its
/// timeout), with the moment to ask again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    Answered(DispatchBackend),
    Unanswered { retry_at: Instant },
}

static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

/// How long an unanswered probe waits before the next one. A Hyprland
/// slow at login must not pin the classic dialect for the whole process,
/// and a frozen one must not be asked on every frame either (the showcase
/// shows [`backend`] in a view).
const REPROBE_AFTER: Duration = Duration::from_secs(10);

/// The dispatch dialect for this process. Hyprland's first answer is kept
/// for good; until one comes, the classic dialect is used and the probe
/// runs again at most once per [`REPROBE_AFTER`] (the same "no per-frame
/// IPC spawns" discipline the window-state reads keep).
pub fn backend() -> DispatchBackend {
    let mut probe = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    let (backend, next) = probe_step(*probe, Instant::now(), || {
        hyprctl::run(["repl", "return 1"]).map(|out| (out.status.success(), out.stdout))
    });
    *probe = Some(next);
    backend
}

/// One look at the probe: the kept answer, or the classic dialect while an
/// unanswered probe waits, or a new question through `ask` (the exit
/// status and stdout of `hyprctl repl "return 1"`, `Err` when nothing
/// answered). Pure apart from `ask`, so the caching is unit-testable.
fn probe_step(
    state: Option<Probe>,
    now: Instant,
    ask: impl FnOnce() -> Result<(bool, Vec<u8>), String>,
) -> (DispatchBackend, Probe) {
    match state {
        Some(Probe::Answered(backend)) => return (backend, Probe::Answered(backend)),
        Some(waiting @ Probe::Unanswered { retry_at }) if now < retry_at => {
            return (DispatchBackend::Classic, waiting);
        }
        _ => {}
    }
    match ask() {
        Ok((success, stdout)) => {
            let backend = backend_from_reply(success, &stdout);
            (backend, Probe::Answered(backend))
        }
        Err(_) => (
            DispatchBackend::Classic,
            Probe::Unanswered {
                retry_at: now + REPROBE_AFTER,
            },
        ),
    }
}

/// Hyprland's answer to `hyprctl repl "return 1"`: a Lua provider prints
/// `1`. Anything else (an error line, `ok`, nothing, a failed exit) is a
/// session without a Lua runtime on `repl`, so the classic dialect.
fn backend_from_reply(success: bool, stdout: &[u8]) -> DispatchBackend {
    if success && String::from_utf8_lossy(stdout).trim() == "1" {
        DispatchBackend::LuaRepl
    } else {
        DispatchBackend::Classic
    }
}

/// A resolved handle to this process's own window: the `address:0x…`
/// selector every `hyprctl`/`hl.dsp` call below targets it with,
/// independent of focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHandle {
    /// Always pre-formatted as the full `"address:0x…"` selector — every
    /// call site below needs it in exactly this form.
    selector: String,
}

impl WindowHandle {
    /// The bare `0x…` address (no `address:` prefix), for comparing
    /// against `hyprctl clients -j`'s own unprefixed `address` field.
    /// `pub(crate)` (not just used inside this module) so
    /// `chrome::Controller` can seed its own `active_address` from a
    /// resolved handle directly — see that field's doc for why.
    pub(crate) fn bare(&self) -> &str {
        self.selector
            .strip_prefix("address:")
            .unwrap_or(&self.selector)
    }

    /// The full `"address:0x…"` selector string, exactly as passed to
    /// `hyprctl`/`hl.dsp` calls elsewhere in this module — used by
    /// `hyprland::{signal_theme,signal_glass_preset}` (which live outside
    /// this module) to tag the window a resolved handle refers to, the
    /// same selector [`dispatch`] itself targets.
    pub(crate) fn selector(&self) -> &str {
        &self.selector
    }
}

#[cfg(test)]
impl WindowHandle {
    /// Test-only constructor — lets `chrome::mod`'s own tests build a fake
    /// handle without this module's private `selector` field, the same
    /// shape this module's own `tests::handle()` builds directly (private
    /// field access, being in the same module).
    pub(crate) fn for_test(bare_address: &str) -> Self {
        Self {
            selector: format!("address:{bare_address}"),
        }
    }
}

/// Resolves `pid`'s window handle from a single `hyprctl clients -j`
/// snapshot — the shared lookup behind [`resolve_handle`] (queries our
/// own PID) and the glass-state follower. `None` both when no window has
/// that PID and when the snapshot can't be read: see [`find_by_pid`] for
/// telling the two apart.
pub(super) fn resolve_by_pid(pid: u32) -> Option<WindowHandle> {
    find_by_pid(pid).ok().flatten()
}

/// [`resolve_by_pid`] that tells a missing window (`Ok(None)`) from a
/// `hyprctl clients -j` that could not be run or read (`Err`).
fn find_by_pid(pid: u32) -> Result<Option<WindowHandle>, ()> {
    let output = hyprctl::run(["clients", "-j"]).map_err(|_| ())?;
    if !output.status.success() {
        return Err(());
    }
    let clients: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| ())?;
    let clients = clients.as_array().ok_or(())?;
    Ok(clients.iter().find_map(|client| {
        if client.get("pid")?.as_u64()? == pid as u64 {
            let addr = client.get("address")?.as_str()?;
            Some(WindowHandle {
                selector: format!("address:{addr}"),
            })
        } else {
            None
        }
    }))
}

/// The tags Hyprland currently holds on `handle`'s window, from
/// one `hyprctl clients -j` snapshot, with the trailing `*` Hyprland adds
/// to a dynamic (window-rule) tag stripped. `None` if `hyprctl` fails or
/// the window is gone.
pub(crate) fn window_tags(handle: &WindowHandle) -> Option<Vec<String>> {
    let output = hyprctl::run(["clients", "-j"]).ok()?;
    let clients: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    clients.as_array()?.iter().find_map(|client| {
        let addr = client.get("address")?.as_str()?;
        if !addresses_match(addr, handle.bare()) {
            return None;
        }
        Some(
            client
                .get("tags")?
                .as_array()?
                .iter()
                .filter_map(|tag| tag.as_str())
                .map(|tag| tag.trim_end_matches('*').to_string())
                .collect(),
        )
    })
}

/// Resolves the handle for the client at event-socket address `address`
/// (accepted with or without a leading `0x` — Hyprland's `openwindow>>`
/// event and its `clients -j` `address` field don't agree on that prefix),
/// but only if it also belongs to `pid` — [`own_window_mapped`]'s guard
/// against reacting to some *other* process's window opening at the same
/// time as ours.
fn resolve_by_address(address: &str, pid: u32) -> Option<WindowHandle> {
    let output = hyprctl::run(["clients", "-j"]).ok()?;
    let clients: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    clients.as_array()?.iter().find_map(|client| {
        let addr = client.get("address")?.as_str()?;
        if addresses_match(addr, address) && client.get("pid")?.as_u64()? == pid as u64 {
            Some(WindowHandle {
                selector: format!("address:{addr}"),
            })
        } else {
            None
        }
    })
}

/// Resolves this process's own window handle from `hyprctl clients -j`,
/// matched by PID — the one-shot lookup `chrome::Controller` caches and
/// only re-runs if a later dispatch/fetch can't find the address anymore
/// (window recreated, unlikely but not assumed impossible).
///
/// This is a single snapshot, not a wait: called before Hyprland has
/// actually mapped the toplevel (which only happens on its first buffer
/// commit — strictly later than `iced::window::open`'s `Task` resolving,
/// which is purely client-side), it returns `None` even though the window
/// will exist moments later. [`own_window_mapped`] is the race-free
/// alternative for exactly that "right after `window::open`" moment.
pub fn resolve_handle() -> Option<WindowHandle> {
    resolve_by_pid(std::process::id())
}

/// Hyprland's own event-socket path for this session
/// (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket2.sock`),
/// or `None` off-Hyprland — either env var unset, matching
/// `has_compositor_blur`'s same-shaped check.
pub(super) fn event_socket_path() -> Option<PathBuf> {
    Some(hyprctl::session_dir()?.join(".socket2.sock"))
}

/// The bare address out of a raw Hyprland event-socket line, if it's an
/// `openwindow>>` event — `None` for every other event (`closewindow>>`,
/// `workspace>>`, …) and for a malformed/empty one. Hyprland's own IPC
/// docs give `openwindow`'s data shape as
/// `ADDRESS,WORKSPACENAME,WINDOWCLASS,WINDOWTITLE`; only the first field
/// matters to [`own_window_mapped`]. Pulled out as a pure function so the
/// parsing is unit-testable without a live socket.
fn openwindow_address(line: &str) -> Option<&str> {
    let data = line.strip_prefix("openwindow>>")?;
    let address = data.split(',').next()?;
    (!address.is_empty()).then_some(address)
}

/// Resolves our own window's [`WindowHandle`] the instant Hyprland has
/// actually mapped it, event-driven rather than polled: no sleep loop, no
/// timeout, just a read on Hyprland's own event socket until the
/// `openwindow>>` event for *this* window arrives.
///
/// Exists because [`resolve_handle`]'s single `clients -j` snapshot is
/// **not** safe to call right after `iced::window::open`'s `Task`
/// resolves: that resolution is purely client-side (winit's window
/// exists), while Hyprland only maps the toplevel — and so only makes it
/// appear in `clients -j` — on its first buffer commit, which happens
/// some indeterminate (but usually short) time later. Calling
/// `resolve_handle` in that gap silently finds nothing, and every
/// selector built from it is a no-op `hyprctl`/`hl.dsp` call.
///
/// Race-free by construction: the event socket is connected *before* the
/// re-check that follows it, so an `openwindow` event firing between the
/// first snapshot and the connect is never lost — it will simply be
/// sitting unread on the socket by the time the read loop starts.
///
/// The wait runs on a thread of its own, never on the executor that runs
/// the caller's `Task`: windows that are slow to map, or never mapped,
/// can't hold up any other task. That thread ends once the window is
/// found, the socket closes, or this future has been dropped (seen at the
/// next event Hyprland sends).
///
/// Returns `None` — falls back silently, exactly like every other public
/// function in this module and in the parent `hyprland` module — when:
/// this isn't a Hyprland session, `hyprctl clients -j` can't be read, the
/// event socket can't be connected or closes first (Hyprland exiting),
/// or the compositor can't see this process's PID at all (see
/// [`compositor_sees_our_pid`]), so that no window of ours could ever be
/// listed under it.
pub async fn own_window_mapped() -> Option<WindowHandle> {
    let (sender, receiver) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("hyprnux-own-window".into())
        .spawn(move || {
            let found = wait_for_own_window(std::process::id(), &sender);
            let _ = sender.send(found);
        });
    if spawned.is_err() {
        return None;
    }
    receiver.await.ok().flatten()
}

/// [`own_window_mapped`]'s wait, blocking, on its own thread. `sender` is
/// only asked whether its future is still waiting.
fn wait_for_own_window(
    pid: u32,
    sender: &oneshot::Sender<Option<WindowHandle>>,
) -> Option<WindowHandle> {
    // Already mapped by the time we're asked — the common case for every
    // caller except the "right after `window::open`" one this exists for.
    // An unreadable snapshot ends the wait: nothing later would be readable
    // either.
    if let Some(handle) = find_by_pid(pid).ok()? {
        return Some(handle);
    }

    let stream = UnixStream::connect(event_socket_path()?).ok()?;
    if !compositor_sees_our_pid(&stream) {
        return None;
    }

    // Re-check now that the socket is connected, not before — see
    // `own_window_mapped`'s doc for why the ordering matters.
    if let Some(handle) = find_by_pid(pid).ok()? {
        return Some(handle);
    }

    wait_on_events(
        BufReader::new(stream),
        |address| resolve_by_address(address, pid),
        || sender.is_canceled(),
    )
}

/// Reads `events` (Hyprland's socket2 lines) until an `openwindow>>` whose
/// address `resolve` turns into a handle: that handle. `None` once the
/// stream ends or fails, or when `canceled` says nobody waits any longer
/// (asked after each event, so a quiet socket keeps the reader until the
/// next one).
fn wait_on_events(
    mut events: impl BufRead,
    resolve: impl Fn(&str) -> Option<WindowHandle>,
    canceled: impl Fn() -> bool,
) -> Option<WindowHandle> {
    let mut line = String::new();
    loop {
        line.clear();
        match events.read_line(&mut line) {
            Ok(0) | Err(_) => return None, // socket closed — Hyprland gone
            Ok(_) => {
                if canceled() {
                    return None;
                }
                let event = line.trim_end_matches(['\r', '\n']);
                // Some other event kind, or someone else's window: keep
                // listening for ours.
                if let Some(handle) = openwindow_address(event).and_then(&resolve) {
                    return Some(handle);
                }
            }
        }
    }
}

/// Whether the compositor can see this process under the PID it lists
/// windows by. `SO_PEERCRED` gives the compositor's PID as this process's
/// PID namespace sees it, and the kernel gives 0 when the compositor lives
/// outside that namespace (Flatpak, `bwrap --unshare-pid`, a container
/// without the host's PIDs): there, `clients -j` lists our window under
/// a PID we don't know, and waiting for ours would never end. A failed
/// query counts as not seen, for the same reason.
fn compositor_sees_our_pid(stream: &UnixStream) -> bool {
    peer_pid(stream).is_some_and(|pid| pid != 0)
}

/// The PID of the process at the other end of `stream`, as this
/// process's PID namespace sees it (`SO_PEERCRED`).
fn peer_pid(stream: &UnixStream) -> Option<libc::pid_t> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `credentials` is a plain `ucred` the kernel fills in, and
    // `length` is its size; the descriptor is `stream`'s own, alive for
    // the call.
    let status = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut credentials as *mut libc::ucred).cast(),
            &mut length,
        )
    };
    (status == 0).then_some(credentials.pid)
}

/// One Hyprland event-socket event `chrome::Controller` reacts to —
/// everything that can change a window's floating/pinned/fullscreen state
/// from *outside* the app (a keybind like `SUPER+V`/`SUPER+F`, `hyprctl`,
/// another tool) instead of through this app's own optimistic
/// button-press dispatch. Every other socket2 line — `workspace>>`,
/// `openwindow>>`/`closewindow>>`, `windowtitle>>`, `movewindow>>`, … — is
/// filtered out by [`parse_chrome_event`] before it ever reaches a
/// consumer: none of those change floating/pinned/fullscreen, so there is
/// nothing here for `Controller` to act on.
///
/// Field/event shapes verified against Hyprland's own IPC docs for the
/// `EVENT>>DATA` line format:
/// - `changefloatingmode>>ADDRESS,FLOATING` and `pin>>ADDRESS,PINSTATE`
///   both carry the address of the window they describe, so applying them
///   is unambiguous regardless of what's currently focused.
/// - `fullscreen>>STATE` carries **no** address at all — it always
///   describes whichever window was active when the state changed. A
///   consumer can only know whether that was *its* window by also
///   tracking `activewindowv2>>ADDRESS`, hence `ActiveWindow` existing
///   here alongside it rather than being handled some other way.
/// - The older `activewindow>>CLASS,TITLE` (no `v2`) is not used: it
///   identifies a window by class/title, not address, which is ambiguous
///   the moment two windows share a class — `activewindowv2` exists
///   precisely to give an unambiguous address instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChromeEvent {
    /// `changefloatingmode>>ADDRESS,FLOATING` (`FLOATING`: `"0"`/`"1"`).
    FloatingMode { address: String, floating: bool },
    /// `pin>>ADDRESS,PINSTATE` (`PINSTATE`: `"0"`/`"1"`).
    Pin { address: String, pinned: bool },
    /// `fullscreen>>STATE` (`STATE`: `"0"`/`"1"`) — see this enum's doc for
    /// why applying it needs the last-seen `ActiveWindow` address too.
    Fullscreen { fullscreen: bool },
    /// `activewindowv2>>ADDRESS` — `None` for the empty-data form Hyprland
    /// emits when nothing is focused (e.g. every window closed).
    ActiveWindow { address: Option<String> },
}

/// True if `a` and `b` name the same Hyprland client address, tolerating
/// the `0x` prefix mismatch between `hyprctl clients -j` (`0x`-prefixed
/// `address` field) and the event socket (bare hex, no prefix — see this
/// module's top doc and [`resolve_by_address`], which needed the same
/// tolerance first).
fn addresses_match(a: &str, b: &str) -> bool {
    a.trim_start_matches("0x") == b.trim_start_matches("0x")
}

/// Whether `address` (as carried by a [`ChromeEvent::FloatingMode`]/`Pin`,
/// or a tracked [`ChromeEvent::ActiveWindow`]) names `handle`'s own
/// window — the filter `chrome::Controller` applies before ever touching
/// its `state` from an event socket line, so another window's floating/
/// pin/fullscreen change never leaks into this one's chrome.
pub(crate) fn event_matches_handle(handle: &WindowHandle, address: &str) -> bool {
    addresses_match(handle.bare(), address)
}

/// Pure parse of one raw, already newline-trimmed `EVENT>>DATA` line into
/// a [`ChromeEvent`] — `None` for every event kind [`ChromeEvent`]'s doc
/// says this module doesn't act on, and for a malformed line of one it
/// does (missing comma, empty address). Split out from the socket-reading
/// loop so the parsing/filtering is unit-testable without a live socket —
/// see this module's tests, matching [`openwindow_address`]'s existing
/// same split for `own_window_mapped`.
fn parse_chrome_event(line: &str) -> Option<ChromeEvent> {
    if let Some(data) = line.strip_prefix("changefloatingmode>>") {
        let (address, floating) = data.split_once(',')?;
        (!address.is_empty()).then(|| ChromeEvent::FloatingMode {
            address: address.to_string(),
            floating: floating == "1",
        })
    } else if let Some(data) = line.strip_prefix("pin>>") {
        let (address, pinned) = data.split_once(',')?;
        (!address.is_empty()).then(|| ChromeEvent::Pin {
            address: address.to_string(),
            pinned: pinned == "1",
        })
    } else if let Some(data) = line.strip_prefix("fullscreen>>") {
        Some(ChromeEvent::Fullscreen {
            fullscreen: data.trim() == "1",
        })
    } else if let Some(data) = line.strip_prefix("activewindowv2>>") {
        let trimmed = data.trim();
        Some(ChromeEvent::ActiveWindow {
            address: (!trimmed.is_empty()).then(|| trimmed.to_string()),
        })
    } else {
        None
    }
}

/// Hyprland's own event socket, subscribed for the lifetime of the window
/// — keeps `chrome::Controller`'s floating/pinned/fullscreen state in step
/// between focus/open events when it changes from outside the app.
/// `Subscription::none()` off Hyprland
/// ([`event_socket_path`] returns `None` — no `XDG_RUNTIME_DIR`/
/// `HYPRLAND_INSTANCE_SIGNATURE`), matching every other Hyprland-optional
/// signal in this crate; `chrome::Controller::subscription` includes this
/// unconditionally, the same way it already includes `window::events()`.
pub(crate) fn events() -> Subscription<ChromeEvent> {
    if event_socket_path().is_none() {
        return Subscription::none();
    }
    Subscription::run(event_stream)
}

fn event_stream() -> impl iced::futures::Stream<Item = ChromeEvent> {
    iced::stream::channel(16, |output: Sender<ChromeEvent>| async move {
        // The actual connect/read/reconnect loop is blocking I/O (see
        // `run_event_socket_loop`'s doc) — run it on its own OS thread,
        // never inline in this async block, so it can never tie up
        // whichever executor thread happens to be driving this
        // subscription (the same "background thread blocks on a real
        // event, forwards it over the channel" shape `appearance::watch`'s
        // inotify thread and this module's own `own_window_mapped` socket
        // read already use elsewhere in this crate).
        std::thread::spawn(move || run_event_socket_loop(output));

        // This task's only job from here on is to exist for as long as
        // iced keeps the subscription alive — the spawned thread does the
        // real work, and iced tears both down together by dropping this
        // future when the subscription stops being returned (process
        // exit, in practice, since `chrome::Controller` includes this
        // unconditionally for the window's entire life).
        std::future::pending::<()>().await;
    })
}

/// Forwards every [`parse_chrome_event`] match on Hyprland's event socket
/// to `output` via `try_send`, for as long as the receiving
/// `chrome::Controller` lives (`try_send` reports disconnected) and
/// [`event_socket_path`] resolves (the env vanished: not Hyprland).
///
/// A full channel drops the event rather than blocking this thread on it:
/// every event here is a refresh signal, not a value that must never be
/// missed — the next relevant event, or this window's own next focus/open
/// round-trip, still converges `Controller`'s state to the truth.
fn run_event_socket_loop(mut output: Sender<ChromeEvent>) {
    let Some(path) = event_socket_path() else {
        return;
    };
    follow_event_socket(&path, |line| match parse_chrome_event(line) {
        Some(event) => match output.try_send(event) {
            Err(err) if err.is_disconnected() => Flow::Stop,
            // Sent, or a full channel: see this function's doc.
            _ => Flow::Continue,
        },
        None => Flow::Continue,
    });
}

/// Whether [`follow_event_socket`] keeps reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flow {
    Continue,
    Stop,
}

/// Reads `path`'s socket line by line into `on_line` until it says
/// [`Flow::Stop`], reconnecting with no timer: a session that delivered
/// lines is retried at once (the socket may still be there), while a failed
/// connect or a session closed before any line waits on inotify for the
/// socket file to change (Hyprland binding it again) before the next try.
/// The watch is set before the first connect, so a socket created in
/// between is never missed. Without inotify (watch limit reached) it stops
/// following after the first closed session; the controller still refreshes
/// on focus and open.
pub(super) fn follow_event_socket(path: &Path, mut on_line: impl FnMut(&str) -> Flow) {
    let mut watch = TargetsWatch::new(vec![path.to_path_buf()]).ok();
    loop {
        let mut delivered = false;
        if let Ok(stream) = UnixStream::connect(path) {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break, // closed: Hyprland restarting or gone
                    Ok(_) => {
                        delivered = true;
                        if on_line(line.trim_end_matches(['\r', '\n'])) == Flow::Stop {
                            return;
                        }
                    }
                }
            }
        }
        if delivered {
            continue;
        }
        let Some(watch) = watch.as_mut() else {
            eprintln!(
                "hyprnux_ui::hyprland: event socket {}: no inotify watch, chrome events stop",
                path.display()
            );
            return;
        };
        eprintln!(
            "hyprnux_ui::hyprland: event socket {}: closed or refused, waiting for it to change",
            path.display()
        );
        if let Err(error) = watch.wait(COALESCE) {
            eprintln!(
                "hyprnux_ui::hyprland: event socket {}: watch failed ({error}), chrome events stop",
                path.display()
            );
            return;
        }
    }
}

/// Reads back `floating`/`pinned`/`fullscreen` for `handle` from
/// `hyprctl clients -j`. Called once on focus-gain and once after a
/// chrome-button press via [`fetch_state`] — never per-frame.
fn read_state(handle: &WindowHandle) -> Option<ChromeState> {
    let output = hyprctl::run(["clients", "-j"]).ok()?;
    let clients: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let bare = handle.bare();
    clients.as_array()?.iter().find_map(|client| {
        if client.get("address")?.as_str()? == bare {
            Some(ChromeState {
                floating: client.get("floating")?.as_bool()?,
                pinned: client.get("pinned")?.as_bool()?,
                fullscreen: client.get("fullscreen")?.as_i64()? != 0,
            })
        } else {
            None
        }
    })
}

/// `hyprctl` argv for `action` against `handle` on `backend` — each
/// element is passed straight to `Command::args`, never through a shell,
/// so there is no shell-interpolation surface (the selector is
/// attacker-uncontrolled hex from our own PID lookup regardless).
/// `None` for `Close`/`Drag`: this module never dispatches those — they
/// are real `iced::window` operations the consumer's `chrome::Controller`
/// issues directly against its own `window::Id`, which this module (a
/// pure `hyprctl` I/O layer) never sees.
///
/// Pulled out of [`dispatch`] as a pure, synchronous function so the
/// backend/action -> argv mapping is unit-testable without spawning a
/// process — see the tests below.
fn command_for(
    action: ChromeAction,
    backend: DispatchBackend,
    handle: &WindowHandle,
) -> Option<Vec<String>> {
    let sel = &handle.selector;
    match (action, backend) {
        (ChromeAction::Close | ChromeAction::Drag | ChromeAction::ClusterHover(_), _) => None,

        (ChromeAction::ToggleFloating, DispatchBackend::LuaRepl) => Some(vec![
            "repl".to_string(),
            format!(
                "return hl.dispatch(hl.dsp.window.float({{window='{sel}', action='toggle'}}))"
            ),
        ]),
        (ChromeAction::ToggleFloating, DispatchBackend::Classic) => {
            Some(vec!["dispatch".to_string(), "togglefloating".to_string(), sel.clone()])
        }

        (ChromeAction::TogglePin, DispatchBackend::LuaRepl) => Some(vec![
            "repl".to_string(),
            format!("return hl.dispatch(hl.dsp.window.pin({{window='{sel}', action='toggle'}}))"),
        ]),
        (ChromeAction::TogglePin, DispatchBackend::Classic) => {
            Some(vec!["dispatch".to_string(), "pin".to_string(), sel.clone()])
        }

        // "maximized" is the Lua fullscreen mode that keeps gaps/bars —
        // the "maximize-style" fullscreen the button means, not real edge-to-edge
        // (which would be mode = "fullscreen").
        (ChromeAction::ToggleFullscreen, DispatchBackend::LuaRepl) => Some(vec![
            "repl".to_string(),
            format!(
                "return hl.dispatch(hl.dsp.window.fullscreen({{window='{sel}', mode='maximized', action='toggle'}}))"
            ),
        ]),
        // The classic `fullscreen` dispatcher takes no window selector at
        // all, so the target must be focused first in the same `--batch`
        // call — `fullscreen 1` is the classic maximize-style
        // argument (keeps gaps/bars; `0` would be real fullscreen).
        (ChromeAction::ToggleFullscreen, DispatchBackend::Classic) => Some(vec![
            "--batch".to_string(),
            format!("dispatch focuswindow {sel} ; dispatch fullscreen 1"),
        ]),
    }
}

/// Dispatches `action` against `handle` on a background thread (via
/// `Task::perform`, matching this crate's existing
/// `hyprland::signal_theme`/`signal_glass_preset` convention — off the
/// winit/render thread, never blocking the UI), resolving to
/// `Ok(())`/`Err(message)`.
///
/// `Close`/`Drag` resolve immediately to `Ok(())` without spawning
/// anything — see [`command_for`]; the consumer's `chrome::Controller`
/// handles those directly via `iced::window`.
pub fn dispatch(action: ChromeAction, handle: WindowHandle) -> Task<Result<(), String>> {
    let Some(args) = command_for(action, backend(), &handle) else {
        return Task::done(Ok(()));
    };

    Task::perform(
        async move {
            hyprctl::run(&args).and_then(|out| {
                if out.status.success() {
                    Ok(())
                } else {
                    Err(format!(
                        "hyprctl exited with {}: {}",
                        out.status,
                        String::from_utf8_lossy(&out.stderr)
                    ))
                }
            })
        },
        std::convert::identity,
    )
}

/// Reads `handle`'s live chrome state on a background thread. `None` on
/// any failure (hyprctl unavailable, window no longer present) — the
/// caller (`chrome::Controller`) treats that as "keep the last known/
/// optimistic state and try re-resolving the handle next time" rather
/// than erroring.
pub fn fetch_state(handle: WindowHandle) -> Task<Option<ChromeState>> {
    Task::perform(async move { read_state(&handle) }, std::convert::identity)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(address: &str) -> Option<WindowHandle> {
        (address == "0xours").then(|| WindowHandle::for_test("0xours"))
    }

    /// Other events and someone else's window go by; ours ends the wait.
    #[test]
    fn the_wait_ends_on_our_window() {
        let events =
            "workspace>>2\nopenwindow>>0xtheirs,1,foot,foot\nopenwindow>>0xours,1,app,App\n";
        assert_eq!(
            wait_on_events(events.as_bytes(), found, || false),
            Some(WindowHandle::for_test("0xours"))
        );
    }

    /// The socket closing ends the wait with nothing.
    #[test]
    fn a_closed_socket_ends_the_wait() {
        let events = "workspace>>2\nopenwindow>>0xtheirs,1,foot,foot\n";
        assert_eq!(wait_on_events(events.as_bytes(), found, || false), None);
    }

    /// Once nobody waits, the next event ends the wait, ours or not.
    #[test]
    fn a_dropped_waiter_ends_the_wait_at_the_next_event() {
        let events = "openwindow>>0xours,1,app,App\n";
        assert_eq!(wait_on_events(events.as_bytes(), found, || true), None);
    }

    /// A process in the same PID namespace as the other end of a socket
    /// sees its PID: our own end here.
    #[test]
    fn a_peer_in_our_pid_namespace_is_seen() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        assert_eq!(peer_pid(&ours), Some(std::process::id() as libc::pid_t));
        assert!(compositor_sees_our_pid(&ours));
    }

    fn handle() -> WindowHandle {
        WindowHandle {
            selector: "address:0xdeadbeef".to_string(),
        }
    }

    #[test]
    fn lua_repl_toggle_floating() {
        let args = command_for(
            ChromeAction::ToggleFloating,
            DispatchBackend::LuaRepl,
            &handle(),
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.float({window='address:0xdeadbeef', action='toggle'}))"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn classic_toggle_floating() {
        let args = command_for(
            ChromeAction::ToggleFloating,
            DispatchBackend::Classic,
            &handle(),
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "dispatch".to_string(),
                "togglefloating".to_string(),
                "address:0xdeadbeef".to_string(),
            ]
        );
    }

    #[test]
    fn lua_repl_toggle_pin() {
        let args =
            command_for(ChromeAction::TogglePin, DispatchBackend::LuaRepl, &handle()).unwrap();
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.pin({window='address:0xdeadbeef', action='toggle'}))"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn classic_toggle_pin() {
        let args =
            command_for(ChromeAction::TogglePin, DispatchBackend::Classic, &handle()).unwrap();
        assert_eq!(
            args,
            vec![
                "dispatch".to_string(),
                "pin".to_string(),
                "address:0xdeadbeef".to_string(),
            ]
        );
    }

    #[test]
    fn lua_repl_toggle_fullscreen_uses_maximized_mode() {
        let args = command_for(
            ChromeAction::ToggleFullscreen,
            DispatchBackend::LuaRepl,
            &handle(),
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "repl".to_string(),
                "return hl.dispatch(hl.dsp.window.fullscreen({window='address:0xdeadbeef', mode='maximized', action='toggle'}))"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn classic_toggle_fullscreen_batches_focus_first() {
        let args = command_for(
            ChromeAction::ToggleFullscreen,
            DispatchBackend::Classic,
            &handle(),
        )
        .unwrap();
        assert_eq!(
            args,
            vec![
                "--batch".to_string(),
                "dispatch focuswindow address:0xdeadbeef ; dispatch fullscreen 1".to_string(),
            ]
        );
    }

    /// A Lua provider prints `1`; every other reply is the classic dialect.
    #[test]
    fn only_a_printed_1_is_the_lua_dialect() {
        assert_eq!(backend_from_reply(true, b"1\n"), DispatchBackend::LuaRepl);
        assert_eq!(backend_from_reply(true, b" 1 "), DispatchBackend::LuaRepl);
        assert_eq!(backend_from_reply(true, b"ok"), DispatchBackend::Classic);
        assert_eq!(
            backend_from_reply(true, b"error: unknown request"),
            DispatchBackend::Classic
        );
        assert_eq!(backend_from_reply(true, b""), DispatchBackend::Classic);
        assert_eq!(backend_from_reply(false, b"1"), DispatchBackend::Classic);
    }

    /// Hyprland's answer is kept: the probe is never asked again.
    #[test]
    fn an_answer_is_kept_for_good() {
        let now = Instant::now();
        let (backend, state) = probe_step(None, now, || Ok((true, b"1\n".to_vec())));
        assert_eq!(backend, DispatchBackend::LuaRepl);
        let later = now + REPROBE_AFTER * 100;
        let (again, _) = probe_step(Some(state), later, || panic!("asked again"));
        assert_eq!(again, DispatchBackend::LuaRepl);
    }

    /// The detection used to keep the classic dialect for good when the
    /// probe got no answer (a Hyprland slow at login, past the timeout):
    /// every dispatch then did nothing on a Lua config. Now an unanswered
    /// probe is asked again after a wait, and the Lua answer wins.
    #[test]
    fn an_unanswered_probe_is_asked_again_after_a_wait() {
        let now = Instant::now();
        let (first, state) = probe_step(None, now, || Err("timed out".into()));
        assert_eq!(first, DispatchBackend::Classic);
        let soon = now + REPROBE_AFTER / 2;
        let (waiting, state) = probe_step(Some(state), soon, || panic!("asked within the wait"));
        assert_eq!(waiting, DispatchBackend::Classic);
        let after = now + REPROBE_AFTER;
        let (lua, state) = probe_step(Some(state), after, || Ok((true, b"1".to_vec())));
        assert_eq!(lua, DispatchBackend::LuaRepl);
        assert_eq!(state, Probe::Answered(DispatchBackend::LuaRepl));
    }

    #[test]
    fn close_and_drag_are_never_dispatched() {
        assert!(command_for(ChromeAction::Close, DispatchBackend::LuaRepl, &handle()).is_none());
        assert!(command_for(ChromeAction::Close, DispatchBackend::Classic, &handle()).is_none());
        assert!(command_for(ChromeAction::Drag, DispatchBackend::LuaRepl, &handle()).is_none());
        assert!(command_for(ChromeAction::Drag, DispatchBackend::Classic, &handle()).is_none());
    }

    #[test]
    fn bare_strips_address_prefix() {
        assert_eq!(handle().bare(), "0xdeadbeef");
    }

    #[test]
    fn selector_returns_full_selector_string() {
        assert_eq!(handle().selector(), "address:0xdeadbeef");
    }

    #[test]
    fn openwindow_address_extracts_first_field() {
        assert_eq!(
            openwindow_address("openwindow>>55c3e9dc10c0,1,kitty,~"),
            Some("55c3e9dc10c0"),
        );
    }

    /// `clients -j`'s own `address` field is `0x`-prefixed
    /// (`resolve_by_pid`/`resolve_by_address` both format selectors as
    /// `address:{addr}` straight from it) — `openwindow_address` must not
    /// assume either way, since it only hands the raw field off to
    /// `resolve_by_address`, which does the prefix-tolerant compare.
    #[test]
    fn openwindow_address_passes_through_0x_prefix_untouched() {
        assert_eq!(
            openwindow_address("openwindow>>0x55c3e9dc10c0,1,kitty,~"),
            Some("0x55c3e9dc10c0"),
        );
    }

    #[test]
    fn openwindow_address_rejects_other_event_kinds() {
        assert_eq!(openwindow_address("closewindow>>55c3e9dc10c0"), None);
        assert_eq!(openwindow_address("workspace>>2"), None);
    }

    #[test]
    fn openwindow_address_rejects_empty_address() {
        assert_eq!(openwindow_address("openwindow>>,1,kitty,~"), None);
    }

    #[test]
    fn openwindow_address_rejects_malformed_line() {
        assert_eq!(openwindow_address(""), None);
        assert_eq!(openwindow_address("not an event line"), None);
    }

    /// Held by every test here that reads `XDG_RUNTIME_DIR`:
    /// `event_socket_tests`' socket folder.
    pub(super) static RUNTIME_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Both `event_socket_path` cases, against the fake session of this
    /// crate's tests (`hyprctl::test_session`), never the environment's.
    #[test]
    fn event_socket_path_reads_both_env_vars() {
        use crate::hyprland::hyprctl::test_session;
        let _held = test_session::HELD.lock().unwrap_or_else(|e| e.into_inner());

        test_session::set(Some((Some("/run/user/1000"), Some("abc123_1920"))));
        let with_signature = event_socket_path();
        test_session::set(Some((Some("/run/user/1000"), None)));
        let without_signature = event_socket_path();
        test_session::set(None);

        assert_eq!(
            with_signature,
            Some(PathBuf::from(
                "/run/user/1000/hypr/abc123_1920/.socket2.sock"
            ))
        );
        assert_eq!(without_signature, None);
    }

    // -- `ChromeEvent` parsing/filtering --------------------------

    #[test]
    fn parse_changefloatingmode_extracts_address_and_state() {
        assert_eq!(
            parse_chrome_event("changefloatingmode>>55c3e9dc10c0,1"),
            Some(ChromeEvent::FloatingMode {
                address: "55c3e9dc10c0".to_string(),
                floating: true,
            })
        );
        assert_eq!(
            parse_chrome_event("changefloatingmode>>55c3e9dc10c0,0"),
            Some(ChromeEvent::FloatingMode {
                address: "55c3e9dc10c0".to_string(),
                floating: false,
            })
        );
    }

    #[test]
    fn parse_pin_extracts_address_and_state() {
        assert_eq!(
            parse_chrome_event("pin>>0x55c3e9dc10c0,1"),
            Some(ChromeEvent::Pin {
                address: "0x55c3e9dc10c0".to_string(),
                pinned: true,
            })
        );
    }

    #[test]
    fn parse_fullscreen_has_no_address() {
        assert_eq!(
            parse_chrome_event("fullscreen>>1"),
            Some(ChromeEvent::Fullscreen { fullscreen: true })
        );
        assert_eq!(
            parse_chrome_event("fullscreen>>0"),
            Some(ChromeEvent::Fullscreen { fullscreen: false })
        );
    }

    #[test]
    fn parse_activewindowv2_extracts_address() {
        assert_eq!(
            parse_chrome_event("activewindowv2>>55c3e9dc10c0"),
            Some(ChromeEvent::ActiveWindow {
                address: Some("55c3e9dc10c0".to_string()),
            })
        );
    }

    /// Hyprland emits `activewindowv2>>` with empty data once nothing is
    /// focused (e.g. every window closed) — `None`, not a
    /// zero-length address, is what `Controller` should track then.
    #[test]
    fn parse_activewindowv2_empty_data_means_nothing_focused() {
        assert_eq!(
            parse_chrome_event("activewindowv2>>"),
            Some(ChromeEvent::ActiveWindow { address: None })
        );
    }

    #[test]
    fn parse_rejects_changefloatingmode_missing_comma() {
        assert_eq!(parse_chrome_event("changefloatingmode>>55c3e9dc10c0"), None);
    }

    #[test]
    fn parse_rejects_changefloatingmode_empty_address() {
        assert_eq!(parse_chrome_event("changefloatingmode>>,1"), None);
    }

    #[test]
    fn parse_rejects_pin_empty_address() {
        assert_eq!(parse_chrome_event("pin>>,1"), None);
    }

    #[test]
    fn parse_rejects_unrelated_event_kinds() {
        assert_eq!(parse_chrome_event("workspace>>2"), None);
        assert_eq!(
            parse_chrome_event("openwindow>>55c3e9dc10c0,1,kitty,~"),
            None
        );
        assert_eq!(parse_chrome_event("windowtitle>>55c3e9dc10c0"), None);
        assert_eq!(parse_chrome_event("movewindow>>55c3e9dc10c0,1"), None);
        // The older, address-less `activewindow>>` (no `v2`) is a
        // distinct event kind from `activewindowv2>>` — never mistaken
        // for it (see `ChromeEvent`'s doc for why only the `v2` form is
        // used at all).
        assert_eq!(parse_chrome_event("activewindow>>kitty,~"), None);
    }

    #[test]
    fn parse_rejects_malformed_lines() {
        assert_eq!(parse_chrome_event(""), None);
        assert_eq!(parse_chrome_event("not an event line"), None);
    }

    #[test]
    fn addresses_match_ignores_0x_prefix_on_either_side() {
        assert!(addresses_match("0xdeadbeef", "deadbeef"));
        assert!(addresses_match("deadbeef", "0xdeadbeef"));
        assert!(addresses_match("0xdeadbeef", "0xdeadbeef"));
        assert!(addresses_match("deadbeef", "deadbeef"));
        assert!(!addresses_match("0xdeadbeef", "0xfeedface"));
    }

    #[test]
    fn event_matches_handle_ignores_0x_prefix() {
        // `handle()` is `address:0xdeadbeef` — the event socket's own
        // form of the same address has no `0x` prefix.
        assert!(event_matches_handle(&handle(), "deadbeef"));
        assert!(event_matches_handle(&handle(), "0xdeadbeef"));
        assert!(!event_matches_handle(&handle(), "feedface"));
    }
}

#[cfg(test)]
mod event_socket_tests {
    use super::*;
    use hyprnux_appearance::testing::ScratchDir;
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A fresh folder for a socket: short enough for one wherever the
    /// checkout sits (see [`ScratchDir`]), or [`serve_once`] says so. Made
    /// under [`super::tests::RUNTIME_ENV`]: when this is the process's
    /// first scratch folder, its base is read here, and a test there
    /// changes `XDG_RUNTIME_DIR` for a moment.
    fn socket_dir(label: &str) -> ScratchDir {
        let _env = super::tests::RUNTIME_ENV
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        ScratchDir::new(label)
    }

    /// Binds `path`, serves `text` to the first client, then closes.
    fn serve_once(path: PathBuf, text: &'static str) -> std::thread::JoinHandle<()> {
        // `sun_path` holds 108 bytes: a deep checkout would fail to bind
        // with an obscure error otherwise.
        assert!(
            path.as_os_str().len() < 108,
            "socket path too long for sun_path: {path:?}"
        );
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(text.as_bytes()).unwrap();
        })
    }

    #[test]
    fn the_follower_waits_for_the_socket_and_reconnects_when_it_comes_back() {
        let dir = socket_dir("socket2");
        let path = dir.path().join(".socket2.sock");
        let (tx, rx) = mpsc::channel();
        let follower = {
            let path = path.clone();
            std::thread::spawn(move || {
                follow_event_socket(&path, |line| {
                    tx.send(line.to_string()).unwrap();
                    if line == "stop" {
                        Flow::Stop
                    } else {
                        Flow::Continue
                    }
                })
            })
        };
        let wait = Duration::from_secs(5);

        // The socket appears after the follower started: inotify wakes it.
        serve_once(path.clone(), "first\n").join().unwrap();
        assert_eq!(rx.recv_timeout(wait).unwrap(), "first");

        // Hyprland goes away and binds again: the follower comes back.
        std::fs::remove_file(&path).unwrap();
        serve_once(path.clone(), "stop\n").join().unwrap();
        assert_eq!(rx.recv_timeout(wait).unwrap(), "stop");
        follower.join().unwrap();
    }
}
