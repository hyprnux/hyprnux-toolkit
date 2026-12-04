//! xdg-desktop-portal Settings backend for Hyprnux: publishes the desktop's
//! color scheme, accent, contrast and reduced-motion preferences under
//! `org.freedesktop.appearance`, resolved by `hyprnux-appearance`.

mod portal;
mod resolve;
mod snapshot;
mod watch;

use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;

use hyprnux_appearance::appearance::scheme;
use portal::{Settings, BUS_NAME, INTERFACE, OBJECT_PATH, SIGNAL_SETTING_CHANGED};
use snapshot::diff;
use watch::Watcher;
use zbus::blocking::{Connection, MessageIterator};
use zbus::{message, MatchRule};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xdg-desktop-portal-hyprnux: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// The timer only matters for a moving clock, and only for an instant still
/// ahead: an absolute timer set in the past would fire at once, forever.
fn timer_target(next: Option<i64>, now: i64) -> Option<i64> {
    if resolve::clock_is_frozen() {
        None
    } else {
        next.filter(|&at| at > now)
    }
}

fn run() -> anyhow::Result<()> {
    // Watch before the first resolve, so nothing that changes in between
    // is missed.
    let mut watcher = Watcher::new(scheme::inputs())?;
    let mut last_good = resolve::load_lenient();
    let now = scheme::current_instant();
    let first = resolve::resolve(&last_good, now);
    watcher.arm(timer_target(first.next_transition_unix, now));

    let state = Arc::new(Mutex::new(first.snapshot));
    let connection = zbus::blocking::connection::Builder::session()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, Settings::new(state.clone()))?
        .build()?;
    exit_with_the_bus(&connection)?;

    let mut last_error: Option<String> = None;
    loop {
        watcher.wait()?;
        match resolve::load() {
            Ok(loaded) => {
                last_error = None;
                last_good = loaded;
            }
            Err(e) => {
                // Keep the last good files; say why once per distinct cause.
                let message = e.to_string();
                if last_error.as_deref() != Some(message.as_str()) {
                    eprintln!(
                        "xdg-desktop-portal-hyprnux: keeping the current appearance: {message}"
                    );
                    last_error = Some(message);
                }
            }
        }
        // Always re-evaluate the clock against the last good files, so a
        // day/night wake is never lost to a broken file.
        let now = scheme::current_instant();
        let resolved = resolve::resolve(&last_good, now);
        watcher.arm(timer_target(resolved.next_transition_unix, now));
        publish(&connection, &state, resolved.snapshot);
    }
}

/// Ends the process when its bus connection closes or its name is taken
/// away. The main loop sleeps on the appearance files alone and would
/// otherwise outlive its bus forever, serving nobody (one left
/// behind by every test bench's private bus). Both are clean exits: the
/// unit's `Restart=on-failure` leaves them be.
fn exit_with_the_bus(connection: &Connection) -> zbus::Result<()> {
    let name_lost = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameLost")?
        .add_arg(BUS_NAME)?
        .build();
    // The socket closing ends every message stream with an error first.
    let mut messages = MessageIterator::for_match_rule(name_lost, connection, None)?;
    thread::spawn(move || {
        let why = match messages.next() {
            Some(Ok(_)) => format!("{BUS_NAME} was taken away"),
            Some(Err(e)) => format!("the bus connection closed ({e})"),
            None => "the bus connection closed".to_string(),
        };
        eprintln!("xdg-desktop-portal-hyprnux: {why}, exiting");
        std::process::exit(0);
    });
    Ok(())
}

/// Store the new snapshot, then announce exactly the keys that changed.
fn publish(connection: &Connection, state: &Mutex<snapshot::Snapshot>, new: snapshot::Snapshot) {
    let old = {
        let mut guard = state.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::replace(&mut *guard, new)
    };
    for (namespace, key, value) in diff(&old, &new) {
        if let Err(e) = connection.emit_signal(
            None::<&str>,
            OBJECT_PATH,
            INTERFACE,
            SIGNAL_SETTING_CHANGED,
            &(namespace, key, value),
        ) {
            eprintln!(
                "xdg-desktop-portal-hyprnux: cannot emit SettingChanged for {namespace} {key}: {e}"
            );
        }
    }
}
