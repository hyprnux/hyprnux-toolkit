//! Tells the compositor where this window's menus are served:
//! `org_kde_kwin_appmenu` links the window's `wl_surface` to a D-Bus
//! (service, path), the same way KDE/Qt apps announce theirs. The desktop's
//! menu bar reads the menus from there.
//!
//! Runs on the menu service's own thread, never the toolkit's: it wraps
//! winit's `wl_display` in a second queue (`Backend::from_foreign_display`,
//! as `internal::shortcuts_inhibit` does) and its one roundtrip blocks only
//! that thread, until winit's event loop reads the reply.

use std::ffi::c_void;
use std::ptr::NonNull;

use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_plasma::appmenu::client::org_kde_kwin_appmenu::OrgKdeKwinAppmenu;
use wayland_protocols_plasma::appmenu::client::org_kde_kwin_appmenu_manager::OrgKdeKwinAppmenuManager;

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(State: ignore OrgKdeKwinAppmenuManager);
wayland_client::delegate_noop!(State: ignore OrgKdeKwinAppmenu);

/// This window's link to the compositor's appmenu manager, when it has one.
pub(crate) struct Announcer {
    queue: EventQueue<State>,
    surface: WlSurface,
    manager: Option<OrgKdeKwinAppmenuManager>,
    appmenu: Option<OrgKdeKwinAppmenu>,
    // Last, so the proxies above go before the connection.
    _connection: Connection,
}

impl Announcer {
    /// # Safety
    /// `display` and `surface` must be winit's live `wl_display` and this
    /// window's `wl_surface`, valid for as long as the `Announcer` lives.
    ///
    /// Blocks for one roundtrip: never call it on the toolkit's thread.
    pub(crate) unsafe fn connect(
        display: NonNull<c_void>,
        surface: NonNull<c_void>,
    ) -> Result<Self, String> {
        // Safety: the caller's contract; the backend never closes a
        // foreign display.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) =
            registry_queue_init::<State>(&connection).map_err(|error| error.to_string())?;
        let qh = queue.handle();
        let manager = globals
            .bind::<OrgKdeKwinAppmenuManager, _, _>(&qh, 1..=2, ())
            .ok();
        // Safety: the caller's contract; this only borrows winit's surface.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast()) }
            .map_err(|error| error.to_string())?;
        let surface = WlSurface::from_id(&connection, id).map_err(|error| error.to_string())?;
        Ok(Self {
            queue,
            surface,
            manager,
            appmenu: None,
            _connection: connection,
        })
    }

    /// Whether the compositor takes appmenu announcements at all.
    pub(crate) fn available(&self) -> bool {
        self.manager.is_some()
    }

    /// Links the window to the menus at (`service`, `path`), which must
    /// already be served.
    pub(crate) fn announce(&mut self, service: &str, path: &str) {
        let Some(manager) = &self.manager else {
            return;
        };
        let qh = self.queue.handle();
        let appmenu = self
            .appmenu
            .get_or_insert_with(|| manager.create(&self.surface, &qh, ()));
        appmenu.set_address(service.to_owned(), path.to_owned());
        self.flush();
    }

    /// Unlinks the window: its menus go back inside it.
    pub(crate) fn withdraw(&mut self) {
        if let Some(appmenu) = self.appmenu.take() {
            appmenu.release();
            self.flush();
        }
    }

    fn flush(&self) {
        if let Err(error) = self.queue.flush() {
            eprintln!("hyprnux-ui: the app menu announcement wasn't sent: {error}");
        }
    }
}
