//! xdg-desktop-portal-hyprnux-screencast: a relay in front of the real
//! ScreenCast portal backend (xdph, `org.freedesktop.impl.portal.desktop.hyprland`).
//!
//! It receives `CreateSession`, `SelectSources` and `Start` from the portal
//! frontend, forwards them to xdph with the same paths and arguments, and
//! returns xdph's answer. In between it may replay the choice the user made a
//! moment ago, so the picker does not show twice for one gesture, and it
//! keeps a preference (never a capture right) for a picker to preselect. See
//! `docs/screencast-relay.md`.
//!
//! Nothing starts this by itself: the portal frontend only calls it once the
//! backend routing (`portals.conf`) names it for the ScreenCast interface
//! (`data/hyprnux-screencast.portal` is the file that makes the name
//! available there).

mod caller;
mod control;
mod decision;
mod desktop;
// Shared with the picker launcher: how a process's program is read.
#[path = "../exe_path.rs"]
mod exe_path;
mod purge;
mod relay;
mod store;
mod wire;

use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use control::Control;
use desktop::Lookup;
use relay::{ScreenCastRelay, Shared, BUS_NAME, OBJECT_PATH, SESSION_INTERFACE};
use store::Store;
use zbus::blocking::{Connection, MessageIterator};
use zbus::{message, MatchRule};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xdg-desktop-portal-hyprnux-screencast: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let store = Store::default_location();
    let shared = Shared::new(store.clone(), Lookup::from_env());
    let connection = zbus::blocking::connection::Builder::session()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, ScreenCastRelay::new(shared.clone()))?
        .serve_at(OBJECT_PATH, Control::new(shared.clone()))?
        .build()?;
    shared.set_connection(connection.inner().clone());
    exit_with_the_bus(&connection)?;
    forget_lost_frontend(&connection, shared.clone())?;
    forward_closed(&connection, shared)?;
    // Once, at the first start, on a thread of its own: it never delays the
    // portal, and a failure only means trying again at the next start.
    purge::spawn(connection.clone(), store);
    // Everything happens on the bus connection's own threads.
    loop {
        thread::park();
    }
}

/// Ends the process when its bus connection closes or its name is taken
/// away: the same clean exit the Settings backend makes.
fn exit_with_the_bus(connection: &Connection) -> zbus::Result<()> {
    let name_lost = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameLost")?
        .add_arg(BUS_NAME)?
        .build();
    let mut messages = MessageIterator::for_match_rule(name_lost, connection, None)?;
    thread::spawn(move || {
        let why = match messages.next() {
            Some(Ok(_)) => format!("{BUS_NAME} was taken away"),
            Some(Err(e)) => format!("the bus connection closed ({e})"),
            None => "the bus connection closed".to_string(),
        };
        eprintln!("xdg-desktop-portal-hyprnux-screencast: {why}, exiting");
        std::process::exit(0);
    });
    Ok(())
}

/// Forgets what a portal frontend held when it goes away (it exits, crashes
/// or is restarted), the way the bus says it: `NameOwnerChanged`. Only the
/// bus daemon's own signals count: the sender is the daemon, which a client
/// cannot be, or the signal is dropped. Without this, sessions the new
/// frontend can never close would pile up (only the connection that created
/// a session may use it) and a picker could stay up with nobody to answer.
fn forget_lost_frontend(connection: &Connection, shared: Arc<Shared>) -> zbus::Result<()> {
    let changed = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .build();
    let messages = MessageIterator::for_match_rule(changed, connection, None)?;
    let connection = connection.clone();
    thread::spawn(move || {
        for message in messages {
            let Ok(message) = message else { break };
            let Ok((name, old_owner, new_owner)) =
                message.body().deserialize::<(String, String, String)>()
            else {
                continue;
            };
            if let Some(owner) = relay::departed_frontend(&name, &old_owner, &new_owner) {
                relay::drop_frontend(&shared, &connection, owner);
            }
        }
    });
    Ok(())
}

/// Re-emits, from our own session objects, the `Closed` signal the backend
/// sends when it ends a session by itself. Only the backend's own signals
/// count: the sender is checked against the current owner of its name.
fn forward_closed(connection: &Connection, shared: Arc<Shared>) -> zbus::Result<()> {
    let closed = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .interface(SESSION_INTERFACE)?
        .member("Closed")?
        .build();
    let messages = MessageIterator::for_match_rule(closed, connection, None)?;
    let connection = connection.clone();
    thread::spawn(move || {
        for message in messages {
            let Ok(message) = message else { break };
            let header = message.header();
            let (Some(sender), Some(path)) = (header.sender(), header.path()) else {
                continue;
            };
            if relay::upstream_owner(&connection).as_deref() != Some(sender.as_str()) {
                continue;
            }
            relay::closed_upstream(&shared, &connection, path.as_str());
        }
    });
    Ok(())
}
