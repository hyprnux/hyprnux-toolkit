//! An app's menus (File, Edit, View…), shown in its own window or handed
//! to the desktop's menu bar, as the `showAppMenus` setting says.
//!
//! Handed to the bar, they travel the way KDE/Qt apps' menus do: served
//! on the session bus as `com.canonical.dbusmenu` (at `/MenuBar`), and
//! linked to the window through the `org_kde_kwin_appmenu` Wayland
//! protocol. The menus stay in the window whenever the compositor doesn't
//! take that protocol, so they never vanish for lack of a bar; and no bus
//! name is taken until they actually leave the window.
//!
//! An app:
//! 1. chains [`attach`] after opening its window and listens to
//!    [`subscription`], routing both into [`AppMenus::update`];
//! 2. describes its menus as an [`AppMenu`] (rebuilt from its state, like a
//!    view) and puts [`AppMenus::view`] where its menu bar goes.
//!
//! [`AppMenus::view`] also publishes the menus to the bar: that is the one
//! place that sees them as they are now. One window per app; a shortcut an
//! item shows is not bound by this module, the app handles its keys.
//!
//! Any process of the session can click an exported row, as with every
//! DBusMenu app: a row counts as a keyboard shortcut, never as a
//! confirmation. A row that deletes, resets, runs as root or can't be
//! undone must open the app's own confirmation, not act directly.

#[cfg(target_os = "linux")]
mod announce;
mod bar;
#[cfg(target_os = "linux")]
mod dbusmenu;
mod model;
#[cfg(target_os = "linux")]
mod service;
#[cfg(not(target_os = "linux"))]
#[path = "service_not_linux.rs"]
mod service;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use iced::futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use iced::widget::Space;
use iced::{window, Element, Subscription, Task};

pub use model::{AppMenu, Item, Menu};

use model::Node;
use service::{Command, ServiceEvent};

use crate::theme::HyprnuxTheme;

/// What the menu service reports; hand it to [`AppMenus::update`].
#[derive(Debug, Clone)]
pub struct Event(Inner);

#[derive(Debug, Clone)]
enum Inner {
    Attached,
    Service(ServiceEvent),
}

/// The process's link to its menu service.
struct Link {
    events: UnboundedSender<ServiceEvent>,
    receiver: Mutex<Option<UnboundedReceiver<ServiceEvent>>>,
    commands: Mutex<Option<UnboundedSender<Command>>>,
}

fn link() -> &'static Link {
    static LINK: OnceLock<Link> = OnceLock::new();
    LINK.get_or_init(|| {
        let (events, receiver) = mpsc::unbounded();
        Link {
            events,
            receiver: Mutex::new(Some(receiver)),
            commands: Mutex::new(None),
        }
    })
}

fn send(command: Command) {
    let commands = link()
        .commands
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(commands) = commands.as_ref() {
        let _ = commands.unbounded_send(command);
    }
}

/// Starts the menu service for the window `id`: call it once, after the
/// app's main window opens, for a window that lives as long as the process
/// (the service keeps using its Wayland surface). A second call is ignored.
pub fn attach(id: window::Id) -> Task<Event> {
    static ATTACHED: AtomicBool = AtomicBool::new(false);
    if ATTACHED.swap(true, Ordering::SeqCst) {
        eprintln!("hyprnux-ui: app_menu::attach called again; only the first window has menus");
        return Task::none();
    }
    window::run(id, wayland_handles).map(|handles| {
        let commands = service::spawn(handles, link().events.clone());
        *link()
            .commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(commands);
        Event(Inner::Attached)
    })
}

/// The window's raw `(wl_display, wl_surface)`, as address bits: only bits
/// cross to the service thread, which owns the pointers from then on.
fn wayland_handles(window: &dyn window::Window) -> Option<(usize, usize)> {
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
    let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    Some((
        display.display.as_ptr() as usize,
        surface.surface.as_ptr() as usize,
    ))
}

/// The service's reports: whether a menu bar can take the menus, and the
/// rows it clicks. One subscription at a time: a cancelled one hands the
/// reports over to the next.
pub fn subscription() -> Subscription<Event> {
    Subscription::run(events)
}

fn events() -> impl iced::futures::Stream<Item = Event> {
    use iced::futures::StreamExt;
    let receiver = link()
        .receiver
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    match receiver {
        Some(receiver) => Reports(Some(receiver))
            .map(|event| Event(Inner::Service(event)))
            .boxed(),
        // Another subscription holds them.
        None => iced::futures::stream::pending().boxed(),
    }
}

/// The reports' receiver, put back for the next subscription when this
/// one's stream is dropped.
struct Reports(Option<UnboundedReceiver<ServiceEvent>>);

impl iced::futures::Stream for Reports {
    type Item = ServiceEvent;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<ServiceEvent>> {
        match self.0.as_mut() {
            Some(receiver) => std::pin::Pin::new(receiver).poll_next(context),
            None => std::task::Poll::Ready(None),
        }
    }
}

impl Drop for Reports {
    fn drop(&mut self) {
        *link()
            .receiver
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = self.0.take();
    }
}

/// The app's side of its menus: where they show, and which message each
/// row sends.
pub struct AppMenus<Message> {
    /// Whether the compositor takes appmenu announcements.
    consumer: bool,
    actions: RefCell<HashMap<i32, Message>>,
    published: RefCell<Option<Node>>,
    exported: Cell<bool>,
}

impl<Message> Default for AppMenus<Message> {
    fn default() -> Self {
        Self {
            consumer: false,
            actions: RefCell::new(HashMap::new()),
            published: RefCell::new(None),
            exported: Cell::new(false),
        }
    }
}

impl<Message: Clone> AppMenus<Message> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies a service report. `Some` is the message of a row the
    /// desktop's menu bar clicked: run it like any other.
    pub fn update(&mut self, event: Event) -> Option<Message> {
        match event.0 {
            Inner::Attached => {
                // The service is new: publish everything again.
                self.published.replace(None);
                self.exported.set(false);
                None
            }
            Inner::Service(ServiceEvent::Consumer(consumer)) => {
                self.consumer = consumer;
                None
            }
            Inner::Service(ServiceEvent::Activated(id)) => self.actions.borrow().get(&id).cloned(),
        }
    }

    /// Whether `menu` shows in the window: when the setting says so, or
    /// when nothing on the desktop can show it.
    pub fn in_window(&self, theme: &HyprnuxTheme) -> bool {
        theme.show_app_menus() || !self.consumer
    }

    /// The menu bar to place in the window: `menu`'s titles, or nothing
    /// when the menus are on the desktop's menu bar. Also publishes `menu`
    /// to that bar.
    pub fn view<'a>(&self, menu: &AppMenu<Message>, theme: &HyprnuxTheme) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.view_with(menu, None, theme)
    }

    /// [`Self::view`] with the menu at `open` shown already open — for a
    /// screenshot without a pointer, not for an app.
    pub fn view_opened<'a>(
        &self,
        menu: &AppMenu<Message>,
        open: usize,
        theme: &HyprnuxTheme,
    ) -> Element<'a, Message>
    where
        Message: 'a,
    {
        self.view_with(menu, Some(open), theme)
    }

    fn view_with<'a>(
        &self,
        menu: &AppMenu<Message>,
        open: Option<usize>,
        theme: &HyprnuxTheme,
    ) -> Element<'a, Message>
    where
        Message: 'a,
    {
        let in_window = self.in_window(theme);
        self.publish(menu, !in_window);
        if in_window {
            bar::menu_bar(menu, open, theme)
        } else {
            Space::new().into()
        }
    }

    fn publish(&self, menu: &AppMenu<Message>, export: bool) {
        let lowered = menu.lower();
        *self.actions.borrow_mut() = lowered.actions;
        let changed = self.published.borrow().as_ref() != Some(&lowered.root);
        if changed {
            send(Command::Publish(lowered.root.clone()));
            self.published.replace(Some(lowered.root));
        }
        if self.exported.get() != export {
            send(Command::Export(export));
            self.exported.set(export);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The service holds the first window's surface for the process: a
    /// second attach starts nothing.
    #[test]
    fn attach_runs_once() {
        let first = attach(window::Id::unique());
        let second = attach(window::Id::unique());
        assert!(
            first.units() > 0,
            "the first call fetches the window's handles"
        );
        assert_eq!(second.units(), 0, "the second call does nothing");
    }
}
