#![forbid(unsafe_code)]
//! Off Linux there is no session bus or Wayland menu protocol to hand the menus to: the service starts
//! no thread, tells the app once that no menu bar takes the menus, and the menus stay in the window.

use iced::futures::channel::mpsc::{self, UnboundedSender};

use super::model::Node;

/// What the app asks of the service.
#[expect(
    dead_code,
    reason = "nothing reads the commands off Linux: no service runs"
)]
#[derive(Debug)]
pub(crate) enum Command {
    /// The menus as they are now.
    Publish(Node),
    /// Whether they go to the desktop's menu bar (`true`) or stay in the
    /// window.
    Export(bool),
}

/// What the service tells the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ServiceEvent {
    /// Whether something on the desktop can show the menus. Sent once, at start.
    Consumer(bool),
    /// A menu bar clicked the row with this id; never sent off Linux.
    #[expect(dead_code, reason = "no menu bar takes the menus off Linux")]
    Activated(i32),
}

/// Starts nothing: reports that no menu bar takes the menus and returns a command channel nobody reads.
pub(crate) fn spawn(
    _handles: Option<(usize, usize)>,
    events: UnboundedSender<ServiceEvent>,
) -> UnboundedSender<Command> {
    let _ = events.unbounded_send(ServiceEvent::Consumer(false));
    let (commands, _unread) = mpsc::unbounded();
    commands
}
