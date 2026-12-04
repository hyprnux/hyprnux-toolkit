//! The menu service thread: it holds the window's [`Announcer`] and, once
//! the menus go to the desktop's menu bar, the session-bus connection
//! serving them. The app talks to it through [`Command`]s and hears back
//! through [`ServiceEvent`]s; it sleeps on its command channel otherwise.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use iced::futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use iced::futures::StreamExt;

use super::announce::Announcer;
use super::dbusmenu::{self, MenuServer, Served, MENU_PATH};
use super::model::{Node, NodeKind, Toggle, ROOT_ID};

/// What the app asks of the service.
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
    /// Whether the compositor takes appmenu announcements, i.e. whether
    /// something on the desktop can show the menus. Sent once, at start.
    Consumer(bool),
    /// A menu bar clicked the row with this id.
    Activated(i32),
}

/// Starts the service for the window whose raw Wayland handles are
/// `handles` (`None` off Wayland). Returns its command channel.
pub(crate) fn spawn(
    handles: Option<(usize, usize)>,
    events: UnboundedSender<ServiceEvent>,
) -> UnboundedSender<Command> {
    let (commands, receiver) = mpsc::unbounded();
    let spawned = std::thread::Builder::new()
        .name("hyprnux-app-menu".into())
        .spawn(move || run(handles, receiver, events));
    if let Err(error) = spawned {
        eprintln!("hyprnux-ui: the app menu service didn't start: {error}");
    }
    commands
}

fn run(
    handles: Option<(usize, usize)>,
    commands: UnboundedReceiver<Command>,
    events: UnboundedSender<ServiceEvent>,
) {
    let announcer = handles.and_then(|(display, surface)| {
        let display = NonNull::new(display as *mut c_void)?;
        let surface = NonNull::new(surface as *mut c_void)?;
        // Safety: `attach` publishes winit's own display and this
        // window's surface, alive for the process; `attach` runs once.
        match unsafe { Announcer::connect(display, surface) } {
            Ok(announcer) => Some(announcer),
            Err(error) => {
                eprintln!("hyprnux-ui: can't announce the app menus: {error}");
                None
            }
        }
    });
    let consumer = announcer.as_ref().is_some_and(Announcer::available);
    let _ = events.unbounded_send(ServiceEvent::Consumer(consumer));
    let Some(announcer) = announcer.filter(|_| consumer) else {
        // Nothing can show the menus outside the window: they stay in it,
        // and no bus name is taken.
        return;
    };
    zbus::block_on(serve(announcer, commands, events, None));
}

/// Applies the app's commands. The bus connection opens the first time
/// the menus are exported, and stays: the window just stops pointing at it.
/// `address` replaces the session bus (tests).
pub(crate) async fn serve(
    mut announcer: impl Announce,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<ServiceEvent>,
    address: Option<String>,
) {
    let served = Arc::new(Mutex::new(Served::new(empty_root())));
    let mut bus: Option<zbus::Connection> = None;
    let mut exported = false;
    while let Some(command) = commands.next().await {
        match command {
            Command::Publish(root) => {
                if let (Some(revision), Some(bus)) = (dbusmenu::replace(&served, root), &bus) {
                    emit_layout_updated(bus, revision).await;
                }
            }
            Command::Export(export) if export != exported => {
                if export && bus.is_none() {
                    let server = MenuServer {
                        served: Arc::clone(&served),
                        events: events.clone(),
                    };
                    match connect(server, address.as_deref()).await {
                        Ok(connection) => bus = Some(connection),
                        Err(error) => {
                            eprintln!("hyprnux-ui: can't serve the app menus on D-Bus: {error}");
                            continue;
                        }
                    }
                }
                match (export, &bus) {
                    (true, Some(bus)) => {
                        let Some(name) = bus.unique_name() else {
                            continue;
                        };
                        announcer.announce(name.as_str(), MENU_PATH);
                    }
                    _ => announcer.withdraw(),
                }
                exported = export;
            }
            Command::Export(_) => {}
        }
    }
    announcer.withdraw();
}

/// The announcement side of [`serve`], so tests can stand in for the
/// compositor.
pub(crate) trait Announce {
    fn announce(&mut self, service: &str, path: &str);
    fn withdraw(&mut self);
}

impl Announce for Announcer {
    fn announce(&mut self, service: &str, path: &str) {
        Announcer::announce(self, service, path);
    }

    fn withdraw(&mut self) {
        Announcer::withdraw(self);
    }
}

async fn connect(server: MenuServer, address: Option<&str>) -> zbus::Result<zbus::Connection> {
    let builder = match address {
        Some(address) => zbus::connection::Builder::address(address)?,
        None => zbus::connection::Builder::session()?,
    };
    builder.serve_at(MENU_PATH, server)?.build().await
}

async fn emit_layout_updated(bus: &zbus::Connection, revision: u32) {
    let emitted = match bus
        .object_server()
        .interface::<_, MenuServer>(MENU_PATH)
        .await
    {
        Ok(server) => MenuServer::layout_updated(server.signal_emitter(), revision, ROOT_ID).await,
        Err(error) => Err(error),
    };
    if let Err(error) = emitted {
        eprintln!("hyprnux-ui: the app menu update wasn't signalled: {error}");
    }
}

fn empty_root() -> Node {
    Node {
        id: ROOT_ID,
        kind: NodeKind::Root,
        label: String::new(),
        enabled: true,
        toggle: Toggle::None,
        shortcut: None,
        children: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_menu::dbusmenu::Layout;
    use crate::app_menu::model::{AppMenu, Item, Menu};
    use hyprnux_appearance::testing::ScratchDir;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command as Process, Stdio};
    use zbus::zvariant::Value;

    /// A private session bus in a test's own folder, never the user's own.
    struct TestBus {
        daemon: Child,
        address: String,
        // Dropped after the daemon is stopped (fields drop after `drop`).
        _dir: ScratchDir,
    }

    impl TestBus {
        fn start(label: &str) -> Self {
            // Short (see `ScratchDir`): dbus-daemon refuses a socket path
            // past 99 bytes.
            let dir = ScratchDir::new(&format!("dbus-{label}"));
            let mut daemon = Process::new("dbus-daemon")
                .args([
                    "--config-file=/usr/share/dbus-1/session.conf",
                    "--nofork",
                    "--print-address",
                ])
                .arg(format!(
                    "--address=unix:path={}",
                    dir.path().join("bus").display()
                ))
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon");
            let mut address = String::new();
            BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            Self {
                daemon,
                address: address.trim().to_owned(),
                _dir: dir,
            }
        }
    }

    impl Drop for TestBus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    /// Stands in for the compositor: reports what the window announces.
    struct Recorder(UnboundedSender<String>);

    impl Announce for Recorder {
        fn announce(&mut self, service: &str, path: &str) {
            let _ = self.0.unbounded_send(format!("{service} {path}"));
        }

        fn withdraw(&mut self) {
            let _ = self.0.unbounded_send("withdraw".into());
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Save,
        Wrap,
    }

    fn menus(wrap: bool) -> AppMenu<Msg> {
        AppMenu::new()
            .menu(
                Menu::new("File")
                    .item(Item::new("Save", Msg::Save))
                    .item(Item::disabled("Print")),
            )
            .menu(Menu::new("View").item(Item::new("Wrap lines", Msg::Wrap).checked(wrap)))
    }

    fn child(layout: &Layout, index: usize) -> Layout {
        Layout::try_from(layout.children[index].try_clone().unwrap()).unwrap()
    }

    fn label(layout: &Layout) -> String {
        String::try_from(layout.properties["label"].try_clone().unwrap()).unwrap()
    }

    /// The whole path on a real bus: the menus are served once exported,
    /// the window is pointed at them, a click comes back as the row's id,
    /// a change is signalled, and withdrawing unlinks the window.
    #[test]
    fn exported_menus_are_served_clicked_and_withdrawn() {
        let bus = TestBus::start("serve");
        let (announced, mut announcements) = mpsc::unbounded();
        let (commands, receiver) = mpsc::unbounded();
        let (events, mut reports) = mpsc::unbounded();
        let address = bus.address.clone();
        let announcer = Recorder(announced);
        let server = std::thread::spawn(move || {
            zbus::block_on(serve(announcer, receiver, events, Some(address)))
        });

        let lowered = menus(true).lower();
        let save = lowered.root.children[0].children[0].id;
        let print = lowered.root.children[0].children[1].id;
        commands
            .unbounded_send(Command::Publish(lowered.root))
            .unwrap();
        commands.unbounded_send(Command::Export(true)).unwrap();

        zbus::block_on(async {
            let client = zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap();
            // Announced only once served.
            let announced = announcements.next().await.unwrap();
            let (service, path) = announced.split_once(' ').unwrap();
            assert_eq!(path, "/MenuBar");

            let reply = client
                .call_method(
                    Some(service),
                    path,
                    Some("com.canonical.dbusmenu"),
                    "GetLayout",
                    &(0i32, -1i32, Vec::<String>::new()),
                )
                .await
                .unwrap();
            let (revision, root): (u32, Layout) = reply.body().deserialize().unwrap();
            assert_eq!(revision, 2, "one publish after the empty start");
            assert_eq!(root.id, 0);
            assert_eq!(label(&child(&root, 0)), "File");
            let view = child(&root, 1);
            let wrap = child(&view, 0);
            assert_eq!(label(&wrap), "Wrap lines");
            assert_eq!(
                i32::try_from(wrap.properties["toggle-state"].try_clone().unwrap()).unwrap(),
                1
            );
            let file = child(&root, 0);
            assert!(
                !bool::try_from(child(&file, 1).properties["enabled"].try_clone().unwrap())
                    .unwrap(),
                "Print sends nothing"
            );

            // A click on Save reaches the app; one on Print, greyed, doesn't;
            // an unknown id is an error.
            let click = |id: i32| {
                let client = client.clone();
                let service = service.to_owned();
                async move {
                    client
                        .call_method(
                            Some(service.as_str()),
                            "/MenuBar",
                            Some("com.canonical.dbusmenu"),
                            "Event",
                            &(id, "clicked", Value::from(0i32), 0u32),
                        )
                        .await
                }
            };
            click(print).await.unwrap();
            click(save).await.unwrap();
            assert!(click(123).await.is_err());
            let mut activated = Vec::new();
            while let Some(report) = reports.next().await {
                if let ServiceEvent::Activated(id) = report {
                    activated.push(id);
                    break;
                }
            }
            assert_eq!(activated, [save]);

            // A changed menu bumps the revision and is signalled.
            let updates = zbus::MessageStream::for_match_rule(
                zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .interface("com.canonical.dbusmenu")
                    .unwrap()
                    .member("LayoutUpdated")
                    .unwrap()
                    .build(),
                &client,
                None,
            )
            .await
            .unwrap();
            let mut updates = updates;
            commands
                .unbounded_send(Command::Publish(menus(false).lower().root))
                .unwrap();
            let signal = updates.next().await.unwrap().unwrap();
            let (revision, parent): (u32, i32) = signal.body().deserialize().unwrap();
            assert_eq!((revision, parent), (3, 0));
        });

        commands.unbounded_send(Command::Export(false)).unwrap();
        drop(commands);
        server.join().unwrap();
        let rest: Vec<String> = zbus::block_on(announcements.collect());
        assert_eq!(
            rest,
            ["withdraw", "withdraw"],
            "on export off, then on shutdown"
        );
    }
}
