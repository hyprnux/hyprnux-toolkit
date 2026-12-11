//! End-to-end: the real relay binary on a PRIVATE dbus-daemon, between a fake
//! portal frontend (owns `org.freedesktop.portal.Desktop`) and a fake backend
//! (owns `org.freedesktop.impl.portal.desktop.hyprland`, the name xdph has).
//! Nothing here touches the user's session bus or the real portals: the bus
//! address is handed only to the child process and to this test's own
//! connections, and every state and data folder is a scratch folder.
//!
//! What it cannot prove: how the real xdph and the real frontend behave.
//! The fake backend only keeps the contract the interface XML states.
//!
//! The relay's own (control) interface only serves a closed list of programs,
//! and this test program is not in it. A DEBUG build of the relay (which is
//! what `cargo test` builds) reads the path of one more program from an
//! environment variable, compiled out of release builds; the fixture gives it
//! this test program's own path, except in the test that checks a program
//! outside the list is refused. So these tests need a debug build.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

use hyprnux_appearance::testing::ScratchDir;
use serde_json::{json, Value as Json};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::{Header, Message};
use zbus::names::ErrorName;
use zbus::zvariant::{Array, ObjectPath, OwnedValue, StructureBuilder, Value};
use zbus::{interface, message, DBusError, MatchRule};

const RELAY: &str = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast";
const BACKEND: &str = "org.freedesktop.impl.portal.desktop.hyprland";
const FRONTEND: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SC: &str = "org.freedesktop.impl.portal.ScreenCast";
const CONTROL: &str = "org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay";
const APP: &str = "org.example.Recorder";
const OBJECTS: u32 = 40;
/// The debug-build hook that lets one more program use the control interface.
const TEST_CALLER_ENV: &str = "HYPRNUX_SCREENCAST_TEST_CALLER_EXE";
/// The environment variable that lets the relay log an app id.
const DEBUG_ENV: &str = "HYPRNUX_SCREENCAST_DEBUG";
/// Longer than the window in which a second session is the same gesture.
const PAST_THE_GESTURE: Duration = Duration::from_millis(5300);
/// The user's permission store, where the portal frontend keeps ScreenCast
/// restore tokens until the relay empties that table.
const PERMISSION_STORE: &str = "org.freedesktop.impl.portal.PermissionStore";
const PERMISSION_STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
/// The relay's marker that the table has been emptied.
const PURGE_MARKER: &str = "screencast-tokens-purged";
/// The shell's socket, in the runtime folder.
const SHELL_SOCKET: &str = "hyprnux-share-picker.sock";
/// The debug-build hooks of the picker launcher: the program that may hold
/// the shell's socket, the program that runs in place of xdph's own picker,
/// and the durations (relay, acknowledgement, choice) in milliseconds.
const SHELL_EXE_ENV: &str = "HYPRNUX_SCREENCAST_TEST_SHELL_EXE";
const ORIGINAL_PICKER_ENV: &str = "HYPRNUX_SCREENCAST_TEST_ORIGINAL_PICKER";
const TIMEOUTS_ENV: &str = "HYPRNUX_SCREENCAST_TEST_TIMEOUTS_MS";
/// The lists xdph gives a picker: two screens, two windows and two workspaces.
const OUTPUT_LIST: &str = "4:DP-2:0:0:2560:1440;8:HDMI-A-1:2560:0:1920:1080;";
const WINDOW_LIST: &str =
    "42[HC>]kitty[HT>]~/src[HE>]0[HA>]7[HC>]firefox[HT>]Mozilla Firefox[HE>]0[HA>]";
const WORKSPACE_LIST: &str =
    "3[HN>]3:web[HM>]1:4:DP-2[HE>]11[HN>]4:chat[HM>]2:4:DP-28:HDMI-A-1[HE>]";
const WORKSPACE_LIST_ENV: &str = "XDPH_WORKSPACE_SHARING_LIST_V3";
/// What the stand-in for xdph's own picker (`/bin/sh -c <this> ...`) prints:
/// its first two arguments and a variable of the environment, as a selection
/// line, which shows what the launcher handed it.
const PROBE: &str =
    "printf '[SELECTION]/screen:%s|%s|%s\\n' \"$0\" \"$1\" \"$HYPRNUX_TEST_MARKER\"";
const MARKER: &str = "marker-4711";

type Reply = (u32, HashMap<String, OwnedValue>);
/// A D-Bus error: its name and its message.
type Failure = (String, String);
/// A row of `PendingRequests`: app id, name, icon, remember allowed, then the
/// preference (kind, output, window class, readable name, date), then the
/// relay's own id for the request, the source types the app asked for and the
/// phase of the request (0 waiting for the choice, 1 a `Start` in progress).
type PendingRow = (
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
/// A row of `RememberedApps`: app id, name, icon, kind, output, window class,
/// readable name, date.
type RememberedRow = (String, String, String, u32, String, String, String, i64);

/// How a fixture starts the relay.
#[derive(Clone, Copy)]
struct Options {
    /// The fake backend is on the bus.
    backend: bool,
    /// This test program is on the relay's list of control callers.
    listed: bool,
    /// The relay is in debugging mode (it may log an app id).
    debug: bool,
    /// A fake permission store is on the bus before the relay starts.
    store: Option<StoreSetup>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            backend: true,
            listed: true,
            debug: false,
            store: None,
        }
    }
}

fn request(n: u32) -> String {
    format!("/org/freedesktop/portal/desktop/request/1_9/r{n}")
}

fn session(n: u32) -> String {
    format!("/org/freedesktop/portal/desktop/session/1_9/s{n}")
}

// ---------------------------------------------------------------- the fake backend

/// One call the backend received, reduced to what the tests look at.
#[derive(Clone, Debug)]
struct Call {
    method: &'static str,
    handle: String,
    session: String,
    app_id: String,
    types: Option<u32>,
    multiple: Option<bool>,
    persist_mode: Option<u32>,
    /// `None`: no `restore_data` was sent. `Some(token)`: one was, carrying
    /// that `token` in its private payload (`Some(None)`: none found).
    restore: Option<Option<u64>>,
}

#[derive(Default)]
struct Log {
    calls: Vec<Call>,
    /// `session-close <path>` and `request-close <path>`.
    closes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Remember {
    No,
    Transient,
    Permanent,
}

/// What the restore data of a grant says the source is: how xdph writes it
/// for a screen, for a rectangle of a screen and for a workspace.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Payload {
    Monitor,
    Region,
    Workspace,
}

#[derive(Clone, Copy, Debug)]
enum StartMode {
    Grant {
        token: u64,
        remember: Remember,
        source_type: u32,
        payload: Payload,
    },
    /// The user cancels in the picker.
    Cancel,
    /// The backend answers with an error.
    Refuse,
    /// The backend says it is not there.
    Gone,
}

struct Backend {
    log: Arc<Mutex<Log>>,
    mode: Arc<Mutex<StartMode>>,
    /// While set, `Start` waits (without blocking the backend's other calls).
    held: Arc<Mutex<bool>>,
    /// While set, `SelectSources` waits: where xdph shows its picker.
    held_select: Arc<Mutex<bool>>,
    /// The request handles whose `SelectSources` waits, whatever `held_select`
    /// says: one request held while another goes through.
    held_handles: Arc<Mutex<Vec<String>>>,
    fail_create: Arc<Mutex<bool>>,
    /// While set, the answers to `CreateSession` and `SelectSources` carry
    /// restore data and a persistence mode (a backend that does what no real
    /// one does, to see that nothing of it reaches the app).
    leak: Arc<Mutex<bool>>,
}

/// Yields to the executor once, so a loop can wait without blocking it.
struct YieldNow(bool);

impl Future for YieldNow {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

fn restore_value(token: u64) -> Value<'static> {
    restore_value_of(Payload::Monitor, token)
}

/// The `(suv)` restore data of a grant. A region has its screen and a
/// `(uuuu)` geometry (x, y, width, height: 10, 20, 300, 200), a workspace
/// has its name; the id xdph gave it for the picker's request is not in it.
fn restore_value_of(what: Payload, token: u64) -> Value<'static> {
    let mut payload: HashMap<String, Value<'static>> = HashMap::new();
    payload.insert("token".to_string(), Value::from(token));
    match what {
        Payload::Monitor => {
            payload.insert("output".to_string(), Value::from("DP-2".to_string()));
        }
        Payload::Region => {
            payload.insert("output".to_string(), Value::from("DP-2".to_string()));
            payload.insert(
                "geometry".to_string(),
                Value::Structure(
                    StructureBuilder::new()
                        .add_field(10u32)
                        .add_field(20u32)
                        .add_field(300u32)
                        .add_field(200u32)
                        .build()
                        .unwrap(),
                ),
            );
        }
        Payload::Workspace => {
            payload.insert("workspace".to_string(), Value::from("web".to_string()));
        }
    }
    Value::Structure(
        StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(Value::from(payload))))
            .build()
            .unwrap(),
    )
}

fn streams_value(source_type: u32) -> Value<'static> {
    let mut props: HashMap<String, Value<'static>> = HashMap::new();
    props.insert("source_type".to_string(), Value::from(source_type));
    let stream = StructureBuilder::new()
        .add_field(77u32)
        .append_field(Value::from(props))
        .build()
        .unwrap();
    let mut array = Array::new(stream.signature());
    array.append(Value::Structure(stream)).unwrap();
    Value::Array(array)
}

fn owned(value: Value<'static>) -> OwnedValue {
    OwnedValue::try_from(value).unwrap()
}

impl Backend {
    fn record(
        &self,
        method: &'static str,
        handle: &ObjectPath<'_>,
        session: &ObjectPath<'_>,
        app_id: &str,
        options: &HashMap<String, OwnedValue>,
    ) {
        let number = |key: &str| options.get(key).and_then(|v| u32::try_from(v.clone()).ok());
        self.log.lock().unwrap().calls.push(Call {
            method,
            handle: handle.to_string(),
            session: session.to_string(),
            app_id: app_id.to_string(),
            types: number("types"),
            multiple: options.get("multiple").and_then(|v| bool::try_from(v).ok()),
            persist_mode: number("persist_mode"),
            restore: options.get("restore_data").map(|v| token_of(v)),
        });
    }
}

impl Backend {
    /// What `CreateSession` and `SelectSources` answer with: nothing, or in
    /// the leaking mode a restore token and permanent persistence (plus one
    /// harmless key of its own, which must come through).
    fn token_answer(&self) -> HashMap<String, OwnedValue> {
        let mut results = HashMap::new();
        if *self.leak.lock().unwrap() {
            results.insert("restore_data".to_string(), owned(restore_value(666)));
            results.insert("persist_mode".to_string(), owned(Value::from(2u32)));
            results.insert("session_id".to_string(), owned(Value::from(5u32)));
        }
        results
    }
}

/// `v` wrappers peeled off.
fn plain<'a, 'b>(mut value: &'a Value<'b>) -> &'a Value<'b> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

/// The `token` of the private payload of a `(suv)` restore value.
fn token_of(restore: &Value<'_>) -> Option<u64> {
    let Value::Structure(structure) = plain(restore) else {
        return None;
    };
    let Value::Dict(dict) = plain(structure.fields().get(2)?) else {
        return None;
    };
    dict.iter()
        .find_map(|(key, value)| match (plain(key), plain(value)) {
            (Value::Str(name), Value::U64(token)) if name.as_str() == "token" => Some(*token),
            _ => None,
        })
}

#[interface(name = "org.freedesktop.impl.portal.ScreenCast")]
impl Backend {
    #[zbus(
        property(emits_changed_signal = "const"),
        name = "AvailableSourceTypes"
    )]
    fn available_source_types(&self) -> u32 {
        7
    }

    #[zbus(
        property(emits_changed_signal = "const"),
        name = "AvailableCursorModes"
    )]
    fn available_cursor_modes(&self) -> u32 {
        3
    }

    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        6
    }

    async fn create_session(
        &self,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<Reply> {
        self.record("CreateSession", &handle, &session_handle, app_id, &options);
        if *self.fail_create.lock().unwrap() {
            return Err(zbus::fdo::Error::AccessDenied("not today".to_string()));
        }
        Ok((0, self.token_answer()))
    }

    async fn select_sources(
        &self,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<Reply> {
        self.record("SelectSources", &handle, &session_handle, app_id, &options);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let held = *self.held_select.lock().unwrap()
                || self
                    .held_handles
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|h| h == handle.as_str());
            if !held || Instant::now() >= deadline {
                break;
            }
            YieldNow(false).await;
        }
        Ok((0, self.token_answer()))
    }

    async fn start(
        &self,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        _parent_window: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<Reply> {
        self.record("Start", &handle, &session_handle, app_id, &options);
        let deadline = Instant::now() + Duration::from_secs(30);
        while *self.held.lock().unwrap() && Instant::now() < deadline {
            YieldNow(false).await;
        }
        let mode = *self.mode.lock().unwrap();
        match mode {
            StartMode::Cancel => Ok((1, HashMap::new())),
            StartMode::Refuse => Err(zbus::fdo::Error::AccessDenied("nope".to_string())),
            StartMode::Gone => Err(zbus::fdo::Error::ServiceUnknown("gone".to_string())),
            StartMode::Grant {
                token,
                remember,
                source_type,
                payload,
            } => {
                let mut results = HashMap::new();
                results.insert("streams".to_string(), owned(streams_value(source_type)));
                match remember {
                    Remember::No => {}
                    Remember::Transient | Remember::Permanent => {
                        let mode = if remember == Remember::Permanent {
                            2u32
                        } else {
                            1
                        };
                        results.insert("persist_mode".to_string(), owned(Value::from(mode)));
                        results.insert(
                            "restore_data".to_string(),
                            owned(restore_value_of(payload, token)),
                        );
                    }
                }
                Ok((0, results))
            }
        }
    }
}

struct FakeSession {
    path: String,
    log: Arc<Mutex<Log>>,
}

#[interface(name = "org.freedesktop.impl.portal.Session")]
impl FakeSession {
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        1
    }

    fn close(&self) {
        self.log
            .lock()
            .unwrap()
            .closes
            .push(format!("session-close {}", self.path));
    }
}

struct FakeRequest {
    path: String,
    log: Arc<Mutex<Log>>,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl FakeRequest {
    fn close(&self) {
        self.log
            .lock()
            .unwrap()
            .closes
            .push(format!("request-close {}", self.path));
    }
}

// ---------------------------------------------------------------- the fake permission store

/// How the fake permission store misbehaves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum StoreFail {
    Nothing,
    /// `List` says the table does not exist.
    NoTable,
    /// `List` fails.
    List,
    /// `Delete` fails for this entry.
    Delete(&'static str),
}

/// What is in the fake permission store's `screencast` table when the relay
/// starts, and how it fails.
#[derive(Clone, Copy)]
struct StoreSetup {
    tokens: &'static [&'static str],
    fail: StoreFail,
}

struct StoreState {
    tokens: Vec<String>,
    /// `List <table>` and `Delete <table> <id>`, in order.
    calls: Vec<String>,
    fail: StoreFail,
}

/// An error of the permission store, with the name the real one gives it.
#[derive(Debug)]
struct StoreError {
    name: &'static str,
    description: &'static str,
}

impl DBusError for StoreError {
    fn create_reply(&self, call: &Header<'_>) -> zbus::Result<Message> {
        Message::error(call, self.name())?.build(&(self.description,))
    }

    fn name(&self) -> ErrorName<'_> {
        ErrorName::try_from(self.name).expect("a valid error name")
    }

    fn description(&self) -> Option<&str> {
        Some(self.description)
    }
}

struct FakeStore {
    state: Arc<Mutex<StoreState>>,
}

#[interface(name = "org.freedesktop.impl.portal.PermissionStore")]
impl FakeStore {
    fn list(&self, table: &str) -> Result<Vec<String>, StoreError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(format!("List {table}"));
        match state.fail {
            StoreFail::NoTable => Err(StoreError {
                name: "org.freedesktop.portal.Error.NotFound",
                description: "no such table",
            }),
            StoreFail::List => Err(StoreError {
                name: "org.freedesktop.DBus.Error.Failed",
                description: "cannot read the store",
            }),
            _ => Ok(state.tokens.clone()),
        }
    }

    fn delete(&self, table: &str, id: &str) -> Result<(), StoreError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(format!("Delete {table} {id}"));
        if matches!(state.fail, StoreFail::Delete(stubborn) if stubborn == id) {
            return Err(StoreError {
                name: "org.freedesktop.DBus.Error.Failed",
                description: "cannot delete that entry",
            });
        }
        state.tokens.retain(|token| token != id);
        Ok(())
    }
}

// ---------------------------------------------------------------- the fixture

struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Fixture {
    address: String,
    state_home: PathBuf,
    data_home: PathBuf,
    root: PathBuf,
    log: Arc<Mutex<Log>>,
    mode: Arc<Mutex<StartMode>>,
    held: Arc<Mutex<bool>>,
    held_select: Arc<Mutex<bool>>,
    held_handles: Arc<Mutex<Vec<String>>>,
    fail_create: Arc<Mutex<bool>>,
    leak: Arc<Mutex<bool>>,
    /// How the relay is started, now and after a restart.
    options: Options,
    frontend: Connection,
    /// Every `Session.Closed` the frontend hears, as (sender, path). The
    /// bus delivers broadcasts from the backend and from strangers too, so a
    /// test says whose it wants.
    closed: Receiver<(String, String)>,
    /// The runtime folder the picker launcher finds the shell's socket in.
    run_dir: PathBuf,
    /// What the fake permission store holds and was asked.
    store_state: Arc<Mutex<StoreState>>,
    // Dropped in declaration order: the relay is reaped before the bus, and
    // both before the folder they work in is removed.
    relay: Option<Reap>,
    backend: Option<Connection>,
    _store: Option<Connection>,
    _bus: Reap,
    _run_scratch: Option<ScratchDir>,
    _scratch: ScratchDir,
}

impl Fixture {
    fn start(name: &str) -> Self {
        Self::start_with(name, Options::default())
    }

    fn start_with(name: &str, options: Options) -> Self {
        if !cfg!(debug_assertions) {
            panic!(
                "these tests need a debug build: the control-caller hook is compiled out of release builds"
            );
        }
        let scratch = ScratchDir::new(name);
        let root = scratch.path().to_path_buf();
        let state_home = root.join("state");
        let data_home = root.join("data");
        let system_data = root.join("sysdata");
        for dir in [&state_home, &data_home, &system_data] {
            fs::create_dir_all(dir).unwrap();
        }
        let conf = root.join("bus.conf");
        fs::write(
            &conf,
            format!(
                "<busconfig><type>session</type><listen>unix:abstract=hyprnux-screencast-test-{}-{name}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\">\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/>\
                 <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>",
                std::process::id()
            ),
        )
        .unwrap();
        let mut bus = Reap(
            Command::new("dbus-daemon")
                .arg(format!("--config-file={}", conf.display()))
                .args(["--print-address", "--nofork"])
                .stdout(Stdio::piped())
                .spawn()
                .expect("dbus-daemon must be installed to run this test"),
        );
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim().to_string();
        assert!(address.starts_with("unix:"), "bad bus address {address:?}");

        let log = Arc::new(Mutex::new(Log::default()));
        let mode = Arc::new(Mutex::new(StartMode::Grant {
            token: 1,
            remember: Remember::No,
            source_type: 1,
            payload: Payload::Monitor,
        }));
        let held = Arc::new(Mutex::new(false));
        let held_select = Arc::new(Mutex::new(false));
        let held_handles = Arc::new(Mutex::new(Vec::new()));
        let fail_create = Arc::new(Mutex::new(false));
        let leak = Arc::new(Mutex::new(false));
        let backend = options.backend.then(|| {
            let mut builder = zbus::blocking::connection::Builder::address(address.as_str())
                .unwrap()
                .name(BACKEND)
                .unwrap()
                .serve_at(
                    PATH,
                    Backend {
                        log: log.clone(),
                        mode: mode.clone(),
                        held: held.clone(),
                        held_select: held_select.clone(),
                        held_handles: held_handles.clone(),
                        fail_create: fail_create.clone(),
                        leak: leak.clone(),
                    },
                )
                .unwrap();
            for n in 1..=OBJECTS {
                builder = builder
                    .serve_at(
                        session(n),
                        FakeSession {
                            path: session(n),
                            log: log.clone(),
                        },
                    )
                    .unwrap()
                    .serve_at(
                        request(n),
                        FakeRequest {
                            path: request(n),
                            log: log.clone(),
                        },
                    )
                    .unwrap();
            }
            builder.build().unwrap()
        });
        let store_state = Arc::new(Mutex::new(StoreState {
            tokens: options.store.map_or_else(Vec::new, |s| {
                s.tokens.iter().map(|t| t.to_string()).collect()
            }),
            calls: Vec::new(),
            fail: options.store.map_or(StoreFail::Nothing, |s| s.fail),
        }));
        let store = options.store.map(|_| {
            zbus::blocking::connection::Builder::address(address.as_str())
                .unwrap()
                .name(PERMISSION_STORE)
                .unwrap()
                .serve_at(
                    PERMISSION_STORE_PATH,
                    FakeStore {
                        state: store_state.clone(),
                    },
                )
                .unwrap()
                .build()
                .unwrap()
        });
        // A socket's path is short; the runtime folder of the launcher is in
        // the scratch folder when that is short enough, near the root of the
        // temp folder when not.
        let (run_dir, run_scratch) = {
            let inside = root.join("r");
            if inside.join(SHELL_SOCKET).as_os_str().len() < 100 {
                fs::create_dir_all(&inside).unwrap();
                (inside, None)
            } else {
                let short = ScratchDir::under(&std::env::temp_dir(), "r");
                (short.path().to_path_buf(), Some(short))
            }
        };
        fs::set_permissions(&run_dir, fs::Permissions::from_mode(0o700)).unwrap();

        let frontend = zbus::blocking::connection::Builder::address(address.as_str())
            .unwrap()
            .name(FRONTEND)
            .unwrap()
            .build()
            .unwrap();
        let rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .interface("org.freedesktop.impl.portal.Session")
            .unwrap()
            .member("Closed")
            .unwrap()
            .build();
        let iterator = MessageIterator::for_match_rule(rule, &frontend, None).unwrap();
        let (tx, closed) = mpsc::channel();
        thread::spawn(move || {
            for message in iterator.flatten() {
                let header = message.header();
                let sender = header.sender().map(|s| s.to_string());
                let path = header.path().map(|p| p.to_string());
                if tx
                    .send((sender.unwrap_or_default(), path.unwrap_or_default()))
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut fixture = Self {
            address,
            state_home,
            data_home,
            root,
            log,
            mode,
            held,
            held_select,
            held_handles,
            fail_create,
            leak,
            options,
            frontend,
            closed,
            run_dir,
            store_state,
            relay: None,
            backend,
            _store: store,
            _bus: bus,
            _run_scratch: run_scratch,
            _scratch: scratch,
        };
        fixture.spawn_relay();
        fixture
    }

    fn spawn_relay(&mut self) {
        let mut last = String::new();
        for _ in 0..10 {
            let mut command =
                Command::new(env!("CARGO_BIN_EXE_xdg-desktop-portal-hyprnux-screencast"));
            command
                .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                .env("HOME", &self.root)
                .env("XDG_STATE_HOME", &self.state_home)
                .env("XDG_DATA_HOME", &self.data_home)
                .env("XDG_DATA_DIRS", self.root.join("sysdata"))
                .env_remove(TEST_CALLER_ENV)
                .env_remove(DEBUG_ENV)
                // Everything the relay says goes to a file, for the tests
                // that read what it logs.
                .stderr(
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(self.log_file())
                        .unwrap(),
                );
            if self.options.listed {
                // This test program and the picker launcher it runs.
                let launcher =
                    fs::canonicalize(env!("CARGO_BIN_EXE_hyprnux-screencast-picker")).unwrap();
                command.env(
                    TEST_CALLER_ENV,
                    std::env::join_paths([std::env::current_exe().unwrap(), launcher]).unwrap(),
                );
            }
            if self.options.debug {
                command.env(DEBUG_ENV, "1");
            }
            let mut child = Reap(command.spawn().expect("the relay must start"));
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                // `Ping` is answered on any path and is not the control
                // interface, so it works for a caller the relay refuses.
                if self
                    .frontend
                    .call_method(
                        Some(RELAY),
                        PATH,
                        Some("org.freedesktop.DBus.Peer"),
                        "Ping",
                        &(),
                    )
                    .is_ok()
                {
                    self.relay = Some(child);
                    return;
                }
                if let Ok(Some(status)) = child.0.try_wait() {
                    // The old instance may not have left the bus yet.
                    last = format!("exited with {status}");
                    break;
                }
                assert!(Instant::now() < deadline, "the relay never appeared");
                thread::sleep(Duration::from_millis(50));
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("the relay would not stay up: {last}");
    }

    /// The relay is killed and a new one started: what lives only in its
    /// memory is gone, what it wrote down is read again.
    fn restart_relay(&mut self) {
        self.relay = None;
        self.spawn_relay();
    }

    fn state_file(&self) -> PathBuf {
        self.state_home
            .join("hyprnux")
            .join("screencast-relay.json")
    }

    /// Where the relay's standard error goes (every instance appends).
    fn log_file(&self) -> PathBuf {
        self.root.join("relay.log")
    }

    /// What the relay has logged so far.
    fn relay_log(&self) -> String {
        fs::read_to_string(self.log_file()).unwrap_or_default()
    }

    /// The unique bus name of the running relay.
    fn relay_owner(&self) -> String {
        self.frontend
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
                &(RELAY,),
            )
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn set_mode(&self, mode: StartMode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn grant(&self, token: u64, remember: Remember) {
        self.set_mode(StartMode::Grant {
            token,
            remember,
            source_type: 1,
            payload: Payload::Monitor,
        });
    }

    /// The backend gives a region of a screen or a workspace: a virtual
    /// source, as xdph announces both.
    fn grant_virtual(&self, token: u64, remember: Remember, payload: Payload) {
        self.set_mode(StartMode::Grant {
            token,
            remember,
            source_type: 4,
            payload,
        });
    }

    fn calls(&self, method: &str) -> Vec<Call> {
        self.log
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.method == method)
            .cloned()
            .collect()
    }

    fn last_call(&self, method: &str) -> Call {
        self.calls(method).pop().expect("the backend saw that call")
    }

    fn closes(&self) -> Vec<String> {
        self.log.lock().unwrap().closes.clone()
    }

    fn wait_for<T>(&self, what: &str, mut check: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(found) = check() {
                return found;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    // -- what the portal frontend sends --

    fn create(&self, n: u32, app: &str) -> Result<Reply, Failure> {
        self.send(
            "CreateSession",
            &self.frontend,
            n,
            app,
            None,
            HashMap::new(),
        )
    }

    fn select(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
    ) -> Result<Reply, Failure> {
        let options = options
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        self.send("SelectSources", &self.frontend, n, app, None, options)
    }

    fn start_call(&self, n: u32, app: &str) -> Result<Reply, Failure> {
        self.send("Start", &self.frontend, n, app, Some(""), HashMap::new())
    }

    fn send(
        &self,
        method: &str,
        from: &Connection,
        n: u32,
        app: &str,
        parent_window: Option<&str>,
        options: HashMap<String, Value<'static>>,
    ) -> Result<Reply, Failure> {
        let handle = ObjectPath::try_from(request(n)).unwrap();
        let session = ObjectPath::try_from(session(n)).unwrap();
        let result = match parent_window {
            None => from.call_method(
                Some(RELAY),
                PATH,
                Some(SC),
                method,
                &(&handle, &session, app, &options),
            ),
            Some(parent) => from.call_method(
                Some(RELAY),
                PATH,
                Some(SC),
                method,
                &(&handle, &session, app, parent, &options),
            ),
        };
        match result {
            Ok(reply) => Ok(reply.body().deserialize::<Reply>().unwrap()),
            Err(zbus::Error::MethodError(name, description, _)) => {
                Err((name.to_string(), description.unwrap_or_default()))
            }
            Err(other) => panic!("not a D-Bus error: {other}"),
        }
    }

    /// A whole portal exchange for one app: create, select, start.
    fn share(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
    ) -> Result<Reply, Failure> {
        self.create(n, app)?;
        self.select(n, app, options)?;
        self.start_call(n, app)
    }

    /// Create and select only (no start): what the backend is sent.
    fn select_only(&self, n: u32, app: &str, options: &[(&str, Value<'static>)]) -> Call {
        self.create(n, app).unwrap();
        self.select(n, app, options).unwrap();
        self.last_call("SelectSources")
    }

    /// A whole portal exchange (create, select, start) on its own thread,
    /// for a test that looks at the relay while the backend is asking.
    fn share_in_background(
        &self,
        n: u32,
        app: &str,
    ) -> thread::JoinHandle<Result<(), zbus::Error>> {
        let frontend = self.frontend.clone();
        let app = app.to_string();
        thread::spawn(move || {
            let handle = ObjectPath::try_from(request(n)).unwrap();
            let session = ObjectPath::try_from(session(n)).unwrap();
            let options: HashMap<String, Value<'_>> = HashMap::new();
            let body = (&handle, &session, app.as_str(), &options);
            frontend.call_method(Some(RELAY), PATH, Some(SC), "CreateSession", &body)?;
            frontend.call_method(Some(RELAY), PATH, Some(SC), "SelectSources", &body)?;
            frontend
                .call_method(
                    Some(RELAY),
                    PATH,
                    Some(SC),
                    "Start",
                    &(&handle, &session, app.as_str(), "", &options),
                )
                .map(|_| ())
        })
    }

    // -- the relay's control interface --

    fn pending(&self) -> Vec<PendingRow> {
        self.frontend
            .call_method(Some(RELAY), PATH, Some(CONTROL), "PendingRequests", &())
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    /// The error name a control call is refused with.
    fn control_refusal(&self, member: &str, app: Option<&str>) -> String {
        let result = match app {
            Some(app) => {
                self.frontend
                    .call_method(Some(RELAY), PATH, Some(CONTROL), member, &(app,))
            }
            None => self
                .frontend
                .call_method(Some(RELAY), PATH, Some(CONTROL), member, &()),
        };
        match result {
            Err(zbus::Error::MethodError(name, _, _)) => name.to_string(),
            other => panic!("{member} was not refused: {other:?}"),
        }
    }

    fn remembered(&self) -> Vec<RememberedRow> {
        self.frontend
            .call_method(Some(RELAY), PATH, Some(CONTROL), "RememberedApps", &())
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn revoke(&self, app: &str) -> bool {
        self.frontend
            .call_method(Some(RELAY), PATH, Some(CONTROL), "Revoke", &(app,))
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn revoke_all(&self) -> u32 {
        self.frontend
            .call_method(Some(RELAY), PATH, Some(CONTROL), "RevokeAll", &())
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    /// `Answer`: what the user chose for "remember" in the picker.
    fn answer(&self, request: &str, remember: bool) -> Result<(), Failure> {
        match self.frontend.call_method(
            Some(RELAY),
            PATH,
            Some(CONTROL),
            "Answer",
            &(request, remember),
        ) {
            Ok(_) => Ok(()),
            Err(zbus::Error::MethodError(name, description, _)) => {
                Err((name.to_string(), description.unwrap_or_default()))
            }
            Err(other) => panic!("not a D-Bus error: {other}"),
        }
    }

    // -- a picker of ours, as xdph runs it --

    /// Session `n` of `app` is created and its `SelectSources` goes out with
    /// the backend held where xdph shows its picker. Returns the waiting call
    /// and the id of the request the relay lists for it: what a picker of
    /// ours reads from `PendingRequests`.
    fn select_held(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
    ) -> (thread::JoinHandle<Result<(), zbus::Error>>, String) {
        self.create(n, app).unwrap();
        *self.held_select.lock().unwrap() = true;
        let selecting = self.select_in_background(n, app, options);
        let row = self.wait_for("the picker's request", || {
            self.pending().into_iter().find(|r| r.0 == app)
        });
        (selecting, row.9)
    }

    /// The `SelectSources` of session `n` (created already) on its own thread.
    fn select_in_background(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
    ) -> thread::JoinHandle<Result<(), zbus::Error>> {
        let frontend = self.frontend.clone();
        let app_id = app.to_string();
        let options: HashMap<String, Value<'static>> = options
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        thread::spawn(move || {
            let handle = ObjectPath::try_from(request(n)).unwrap();
            let session = ObjectPath::try_from(session(n)).unwrap();
            frontend
                .call_method(
                    Some(RELAY),
                    PATH,
                    Some(SC),
                    "SelectSources",
                    &(&handle, &session, app_id.as_str(), &options),
                )
                .map(|_| ())
        })
    }

    /// Like [`Fixture::select_held`], for a request that comes while another
    /// is being asked: the backend is held for this one's handle alone, so
    /// that it stops there once its turn has come. Returns the waiting call
    /// and the id the relay lists for it.
    fn select_behind(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
    ) -> (thread::JoinHandle<Result<(), zbus::Error>>, String) {
        self.create(n, app).unwrap();
        self.held_handles.lock().unwrap().push(request(n));
        let selecting = self.select_in_background(n, app, options);
        let row = self.wait_for("the queued request", || {
            self.pending().into_iter().find(|r| r.0 == app)
        });
        (selecting, row.9)
    }

    /// The backend lets the request of session `n` go on, and its call returns.
    fn release_behind(&self, n: u32, selecting: thread::JoinHandle<Result<(), zbus::Error>>) {
        self.held_handles
            .lock()
            .unwrap()
            .retain(|handle| *handle != request(n));
        selecting.join().unwrap().unwrap();
    }

    /// The picker is done: the backend goes on and the held call returns.
    fn release_select(&self, selecting: thread::JoinHandle<Result<(), zbus::Error>>) {
        *self.held_select.lock().unwrap() = false;
        selecting.join().unwrap().unwrap();
    }

    /// A whole portal exchange with a picker of ours: it reads the request's
    /// id, says what the user chose for "remember" with `Answer` (nothing at
    /// all when `answer` is `None`, which is xdph's own picker's case), and
    /// lets the backend go on. Then `Start` follows, and its answer is
    /// returned.
    fn share_with_picker(
        &self,
        n: u32,
        app: &str,
        options: &[(&str, Value<'static>)],
        answer: Option<bool>,
    ) -> Result<Reply, Failure> {
        let (selecting, id) = self.select_held(n, app, options);
        if let Some(remember) = answer {
            self.answer(&id, remember).unwrap();
        }
        self.release_select(selecting);
        self.start_call(n, app)
    }

    /// `Start` of session `n` on its own thread (the backend may be held).
    fn start_in_background(
        &self,
        n: u32,
        app: &str,
    ) -> thread::JoinHandle<Result<(), zbus::Error>> {
        let frontend = self.frontend.clone();
        let app = app.to_string();
        thread::spawn(move || {
            let handle = ObjectPath::try_from(request(n)).unwrap();
            let session = ObjectPath::try_from(session(n)).unwrap();
            let options: HashMap<String, Value<'_>> = HashMap::new();
            frontend
                .call_method(
                    Some(RELAY),
                    PATH,
                    Some(SC),
                    "Start",
                    &(&handle, &session, app.as_str(), "", &options),
                )
                .map(|_| ())
        })
    }
}

/// The token the backend found in the `restore_data` it was sent.
fn token_in(call: &Call) -> Option<u64> {
    call.restore.flatten()
}

/// The `persist_mode` a `Start` answer says (the relay always says 0).
fn persist_mode_in(results: &HashMap<String, OwnedValue>) -> Option<u32> {
    results
        .get("persist_mode")
        .and_then(|v| u32::try_from(v.clone()).ok())
}

/// A `Start` answer that carries no restore token: no `restore_data`, and
/// `persist_mode` 0 said out loud.
fn assert_no_token(results: &HashMap<String, OwnedValue>, what: &str) {
    assert!(!results.contains_key("restore_data"), "{what}: {results:?}");
    assert_eq!(persist_mode_in(results), Some(0), "{what}: {results:?}");
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

// ---------------------------------------------------------------- the picker launcher

/// The shell's end of a connection to the launcher.
struct ShellConn {
    reader: BufReader<UnixStream>,
    stream: UnixStream,
    /// The id of the request, once it has been read.
    id: String,
}

impl ShellConn {
    /// The next line the launcher sends; `Json::Null` when it hung up or
    /// sent nothing in time.
    fn line(&mut self) -> Json {
        self.stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut text = String::new();
        match self.reader.read_line(&mut text) {
            Ok(n) if n > 0 => serde_json::from_str(&text).unwrap_or(Json::Null),
            _ => Json::Null,
        }
    }

    /// The launcher's request, whose id the answers then carry.
    fn request(&mut self) -> Json {
        let request = self.line();
        self.id = request["id"].as_str().unwrap_or_default().to_string();
        request
    }

    fn say(&mut self, mut message: Json) {
        message["v"] = json!(1);
        message["id"] = json!(self.id);
        let _ = writeln!(self.stream, "{message}");
    }

    fn shown(&mut self) {
        self.say(json!({"shown": true}));
    }

    fn busy(&mut self) {
        self.say(json!({"busy": true}));
    }

    fn cancelled(&mut self) {
        self.say(json!({"cancelled": true}));
    }

    fn chose(&mut self, target: &str, remember: bool) {
        self.say(json!({"chosen": {"target": target, "remember": remember}}));
    }
}

/// How the launcher is run: what xdph gives it, and the debug-build hooks.
#[derive(Clone)]
struct Run {
    /// The program's arguments.
    args: Vec<String>,
    /// The program that stands for xdph's own picker.
    original: PathBuf,
    /// This test program may hold the shell's socket.
    shell_hook: bool,
    /// Debugging mode.
    debug: bool,
    /// Relay, acknowledgement and choice durations, in milliseconds.
    timeouts: &'static str,
    /// The workspace list xdph gives (an xdph without one gives none).
    workspaces: Option<&'static str>,
}

impl Run {
    /// The stand-in for xdph's own picker is `/bin/sh`, so the arguments are a
    /// script for it ([`PROBE`]) that prints its first two arguments and a
    /// variable of the environment, with `--allow-token` first as xdph gives
    /// it.
    fn new() -> Self {
        Self {
            args: vec![
                "-c".to_string(),
                PROBE.to_string(),
                "--allow-token".to_string(),
                "second arg".to_string(),
            ],
            original: PathBuf::from("/bin/sh"),
            shell_hook: true,
            debug: false,
            timeouts: "5000,5000,15000",
            workspaces: Some(WORKSPACE_LIST),
        }
    }

    fn args(mut self, args: &[&str]) -> Self {
        self.args = args.iter().map(|a| a.to_string()).collect();
        self
    }

    /// What xdph gives a picker when it has no workspace list: the variable
    /// is not there at all.
    fn without_workspaces(mut self) -> Self {
        self.workspaces = None;
        self
    }
}

/// What the launcher did.
struct Ran {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

/// What the stand-in for xdph's own picker prints when [`Run::new`] ran it.
fn original_line() -> String {
    format!("[SELECTION]/screen:--allow-token|second arg|{MARKER}\n")
}

impl Fixture {
    /// A desktop file for `app`, which gives the relay its name and icon.
    fn describe_app(&self, app: &str, name: &str, icon: &str) {
        let apps = self.data_home.join("applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            apps.join(format!("{app}.desktop")),
            format!("[Desktop Entry]\nName={name}\nIcon={icon}\n"),
        )
        .unwrap();
    }

    fn name_has_owner(&self, name: &str) -> bool {
        self.frontend
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(name,),
            )
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    /// What the fake permission store was asked.
    fn store_calls(&self) -> Vec<String> {
        self.store_state.lock().unwrap().calls.clone()
    }

    /// What is left in the fake permission store's table.
    fn store_tokens(&self) -> Vec<String> {
        self.store_state.lock().unwrap().tokens.clone()
    }

    fn purge_marker(&self) -> PathBuf {
        self.state_home.join("hyprnux").join(PURGE_MARKER)
    }

    fn shell_socket(&self) -> PathBuf {
        self.run_dir.join(SHELL_SOCKET)
    }

    /// A fake shell on the shell's socket, running `script` on the first
    /// connection. `None` when nobody connected in time.
    fn serve_shell<T: Send + 'static>(
        &self,
        script: impl FnOnce(&mut ShellConn) -> T + Send + 'static,
    ) -> thread::JoinHandle<Option<T>> {
        let path = self.shell_socket();
        let _ = fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("the fake shell's socket");
        listener.set_nonblocking(true).unwrap();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(20);
            let stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return None,
                }
            };
            stream.set_nonblocking(false).unwrap();
            let mut conn = ShellConn {
                reader: BufReader::new(stream.try_clone().unwrap()),
                stream,
                id: String::new(),
            };
            Some(script(&mut conn))
        })
    }

    /// A socket in the shell's place that nobody listens on.
    fn stale_shell_socket(&self) {
        let path = self.shell_socket();
        let _ = fs::remove_file(&path);
        drop(UnixListener::bind(&path).unwrap());
    }

    /// Runs the launcher as xdph does: the lists in the environment, the
    /// session bus of this fixture, and a runtime folder of its own.
    fn run_picker(&self, run: &Run) -> Ran {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hyprnux-screencast-picker"));
        command
            .args(&run.args)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .env("XDG_RUNTIME_DIR", &self.run_dir)
            .env("XDPH_OUTPUT_SHARING_LIST", OUTPUT_LIST)
            .env("XDPH_WINDOW_SHARING_LIST", WINDOW_LIST)
            .env("HYPRNUX_TEST_MARKER", MARKER)
            .env(ORIGINAL_PICKER_ENV, &run.original)
            .env(TIMEOUTS_ENV, run.timeouts)
            .env_remove(SHELL_EXE_ENV)
            .env_remove(DEBUG_ENV)
            .env_remove(WORKSPACE_LIST_ENV)
            .stdin(Stdio::null());
        if let Some(workspaces) = run.workspaces {
            command.env(WORKSPACE_LIST_ENV, workspaces);
        }
        if run.shell_hook {
            command.env(SHELL_EXE_ENV, std::env::current_exe().unwrap());
        }
        if run.debug {
            command.env(DEBUG_ENV, "1");
        }
        let output = command.output().expect("the launcher must start");
        Ran {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            code: output.status.code(),
        }
    }
}

// ---------------------------------------------------------------- the tests

#[test]
fn sr1_everything_is_forwarded_and_the_answer_comes_back() {
    let f = Fixture::start("sr1");
    f.grant(7, Remember::No);
    let (response, results) = f
        .share(
            1,
            APP,
            &[
                ("types", Value::from(3u32)),
                ("multiple", Value::from(false)),
            ],
        )
        .unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    for method in ["CreateSession", "SelectSources", "Start"] {
        let call = f.last_call(method);
        assert_eq!(call.handle, request(1), "{method}");
        assert_eq!(call.session, session(1), "{method}");
        assert_eq!(call.app_id, APP, "{method}");
    }
    let select = f.last_call("SelectSources");
    assert_eq!((select.types, select.multiple), (Some(3), Some(false)));
    assert_eq!(select.restore, None);
    assert_eq!(select.persist_mode, None);

    // The backend's properties are served as they are (the version capped at 6).
    let get = |name: &str| -> u32 {
        let value: OwnedValue = f
            .frontend
            .call_method(
                Some(RELAY),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(SC, name),
            )
            .unwrap()
            .body()
            .deserialize()
            .unwrap();
        u32::try_from(value).unwrap()
    };
    assert_eq!(get("AvailableSourceTypes"), 7);
    assert_eq!(get("AvailableCursorModes"), 3);
    assert_eq!(get("version"), 6);
    // Nothing was kept, nothing written.
    assert!(!f.state_file().exists());
}

#[test]
fn sr2_the_backends_errors_come_back_untouched() {
    let f = Fixture::start("sr2");
    f.set_mode(StartMode::Refuse);
    f.create(1, APP).unwrap();
    f.select(1, APP, &[]).unwrap();
    let (name, message) = f.start_call(1, APP).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied");
    assert_eq!(message, "nope");
    let (name, message) = {
        *f.fail_create.lock().unwrap() = true;
        f.create(2, APP).unwrap_err()
    };
    assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied");
    assert_eq!(message, "not today");
    f.set_mode(StartMode::Cancel);
    f.create(3, APP).unwrap_err();
    *f.fail_create.lock().unwrap() = false;
    f.create(3, APP).unwrap();
    f.select(3, APP, &[]).unwrap();
    assert_eq!(f.start_call(3, APP).unwrap().0, 1, "a cancel is an answer");
    assert!(!f.state_file().exists());
}

#[test]
fn sr3_a_backend_that_is_not_there_is_reported_and_nothing_is_kept() {
    let f = Fixture::start_with(
        "sr3",
        Options {
            backend: false,
            ..Options::default()
        },
    );
    let (name, _) = f.create(1, APP).unwrap_err();
    assert!(
        name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner"),
        "{name}"
    );
    assert!(!f.state_file().exists());
    assert!(f.remembered().is_empty());
}

#[test]
fn sr4_a_remembered_choice_is_a_private_preference_and_never_a_silent_replay() {
    let mut f = Fixture::start("sr4");
    f.grant(4242, Remember::Permanent);
    // A fresh choice with "remember" on. Whatever the backend answered, the
    // app is handed no restore data, and persistence 0.
    let (response, results) = f.share(1, APP, &[]).unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    assert_no_token(&results, "a fresh choice");
    // The relay kept a preference: the file is 0600 in a 0700 folder, and
    // holds the app, the kind of source and the output, nothing else.
    assert_eq!(mode_of(&f.state_file()), 0o600);
    assert_eq!(mode_of(f.state_file().parent().unwrap()), 0o700);
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP) && text.contains("DP-2"), "{text}");
    for secret in ["token", "hyprland", "restore", "provider", "payload"] {
        assert!(!text.contains(secret), "{secret} is on disk: {text}");
    }
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, APP);
    assert_eq!(rows[0].3, 1, "a monitor");
    assert_eq!(rows[0].4, "DP-2", "the output");
    assert_eq!(rows[0].6, "DP-2", "the readable name");

    // Another session of the same app a moment later is the same gesture:
    // replayed from memory to the backend, no picker. The app still gets no
    // token.
    f.grant(4343, Remember::Permanent);
    let select = f.select_only(2, APP, &[]);
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    assert_eq!(select.persist_mode, Some(2));
    let (response, results) = f.start_call(2, APP).unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    assert_no_token(&results, "a replay");

    // After a restart nothing is in memory and the file holds no restore
    // data: the app is asked again, but the preference is still there.
    f.restart_relay();
    f.grant(4444, Remember::No);
    let select = f.select_only(3, APP, &[]);
    assert_eq!(select.restore, None, "no replay from the file: {select:?}");
    assert_eq!(select.persist_mode, None);
    assert_eq!(f.remembered().len(), 1);

    // An app that asks for permanent persistence itself gets no token either:
    // its name is forgeable. "Remember" only keeps the preference.
    f.grant(4545, Remember::Permanent);
    f.create(4, APP).unwrap();
    f.select(4, APP, &[("persist_mode", Value::from(2u32))])
        .unwrap();
    let (_, results) = f.start_call(4, APP).unwrap();
    assert_no_token(&results, "an app that asked for persistence");
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr5_a_transient_choice_is_the_same_gesture_only_and_never_written() {
    let mut f = Fixture::start("sr5");
    f.grant(11, Remember::Transient);
    f.share(1, APP, &[]).unwrap();
    assert!(!f.state_file().exists());
    let select = f.select_only(2, APP, &[]);
    assert_eq!(token_in(&select), Some(11), "{select:?}");
    f.restart_relay();
    let select = f.select_only(3, APP, &[]);
    assert_eq!(select.restore, None, "nothing survives a restart");
}

#[test]
fn sr6_no_choice_without_the_users_wish_to_remember() {
    let f = Fixture::start("sr6");
    // The backend returns no restore data: the user did not ask to remember.
    f.grant(1, Remember::No);
    f.share(1, APP, &[]).unwrap();
    assert_eq!(f.select_only(2, APP, &[]).restore, None);
    // A cancel is never memorized either.
    f.set_mode(StartMode::Cancel);
    f.share(3, APP, &[]).unwrap();
    f.grant(2, Remember::No);
    assert_eq!(f.select_only(4, APP, &[]).restore, None);
    assert!(!f.state_file().exists());
}

#[test]
fn sr7_it_never_replays_for_what_it_must_not() {
    let f = Fixture::start("sr7");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    // The same question is replayed (the control).
    assert!(f.select_only(2, APP, &[]).restore.is_some());
    // Other types or `multiple`: asked again.
    for (n, options) in [
        (3, vec![("types", Value::from(2u32))]),
        (4, vec![("types", Value::from(3u32))]),
        (5, vec![("multiple", Value::from(true))]),
        (6, vec![("types", Value::from(4u32))]),
        (7, vec![("types", Value::from(true))]),
    ] {
        let select = f.select_only(n, APP, &options);
        assert_eq!(select.restore, None, "{options:?}");
        assert_eq!(select.persist_mode, None, "{options:?}");
    }
    // Another app, an empty app id, a malformed one: asked again.
    for (n, app) in [
        (8, "org.example.Other"),
        (9, ""),
        (10, "has space"),
        (11, "../x"),
    ] {
        assert_eq!(f.select_only(n, app, &[]).restore, None, "{app:?}");
    }
    // An app that brings restore data of its own does not get it to the
    // backend: inside the gesture the request is replayed from ours, with
    // the app's data gone.
    let own = restore_value(1);
    let select = f.select_only(
        12,
        APP,
        &[("restore_data", own), ("persist_mode", Value::from(1u32))],
    );
    assert_eq!(token_in(&select), Some(4242), "ours, never the app's");
    assert_eq!(select.persist_mode, Some(2));
}

#[test]
fn sr8_a_refused_replay_is_forgotten_and_the_picker_shows_next_time() {
    let f = Fixture::start("sr8");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    // The same gesture is replayed, and the backend refuses (the target is
    // gone).
    f.set_mode(StartMode::Refuse);
    f.create(2, APP).unwrap();
    f.select(2, APP, &[]).unwrap();
    assert!(f.last_call("SelectSources").restore.is_some());
    let (name, _) = f.start_call(2, APP).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied");
    // The gesture is forgotten: the next request meets the picker. The
    // preference is not (a refused replay says nothing about what the user
    // chose last time).
    assert_eq!(f.select_only(3, APP, &[]).restore, None);
    assert_eq!(f.remembered().len(), 1);
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP), "{text}");

    // Same when the replay ends in a cancel.
    f.grant(4242, Remember::Permanent);
    f.share(4, APP, &[]).unwrap();
    f.set_mode(StartMode::Cancel);
    f.share(5, APP, &[]).unwrap();
    assert_eq!(f.select_only(6, APP, &[]).restore, None);
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr9_a_backend_that_does_not_answer_changes_nothing() {
    let mut f = Fixture::start("sr9");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    let before = fs::read_to_string(f.state_file()).unwrap();
    f.restart_relay();
    f.set_mode(StartMode::Gone);
    f.create(2, APP).unwrap();
    f.select(2, APP, &[]).unwrap();
    let (name, message) = f.start_call(2, APP).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.ServiceUnknown");
    assert_eq!(message, "gone");
    assert_eq!(fs::read_to_string(f.state_file()).unwrap(), before);
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr10_revoking_forgets_in_memory_and_in_the_file() {
    let f = Fixture::start("sr10");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    f.grant(4243, Remember::Permanent);
    f.share(2, "org.example.Second", &[]).unwrap();
    assert_eq!(f.remembered().len(), 2);
    assert!(!f.revoke("org.example.Unknown"));
    assert!(f.revoke(APP));
    // Not even the same gesture replays it any more.
    assert_eq!(f.select_only(3, APP, &[]).restore, None);
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(
        !text.contains("Recorder") && text.contains("Second"),
        "{text}"
    );
    assert_eq!(f.revoke_all(), 1);
    assert!(f.remembered().is_empty());
    assert!(!fs::read_to_string(f.state_file())
        .unwrap()
        .contains("Second"));
    assert_eq!(f.revoke_all(), 0);
    assert_eq!(f.select_only(4, "org.example.Second", &[]).restore, None);
}

#[test]
fn sr11_only_the_portal_frontend_is_served() {
    let f = Fixture::start("sr11");
    let intruder = zbus::blocking::connection::Builder::address(f.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    let (name, _) = f
        .send("CreateSession", &intruder, 1, APP, None, HashMap::new())
        .unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied");
    assert!(
        f.calls("CreateSession").is_empty(),
        "the backend saw nothing"
    );
    // A session of the frontend cannot be driven by another connection.
    f.create(2, APP).unwrap();
    for method in ["SelectSources", "Start"] {
        let parent = (method == "Start").then_some("");
        let (name, _) = f
            .send(method, &intruder, 2, APP, parent, HashMap::new())
            .unwrap_err();
        assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied", "{method}");
    }
    let closing = intruder
        .call_method(
            Some(RELAY),
            session(2).as_str(),
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &(),
        )
        .unwrap_err();
    assert!(matches!(closing, zbus::Error::MethodError(..)));
    assert!(f.closes().is_empty());
    // And nothing outside the portal's own object paths is exported.
    let handle = ObjectPath::try_from("/org/freedesktop/portal/desktop").unwrap();
    let session_path = ObjectPath::try_from(session(3)).unwrap();
    let rejected = f
        .frontend
        .call_method(
            Some(RELAY),
            PATH,
            Some(SC),
            "CreateSession",
            &(
                &handle,
                &session_path,
                APP,
                HashMap::<String, Value<'_>>::new(),
            ),
        )
        .unwrap_err();
    assert!(matches!(rejected, zbus::Error::MethodError(..)));
}

#[test]
fn sr12_close_and_closed_are_relayed() {
    let f = Fixture::start("sr12");
    f.create(1, APP).unwrap();
    f.create(2, APP).unwrap();
    // The frontend closes session 1: the backend is told, our object goes.
    f.frontend
        .call_method(
            Some(RELAY),
            session(1).as_str(),
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &(),
        )
        .unwrap();
    assert_eq!(f.closes(), vec![format!("session-close {}", session(1))]);
    assert!(f
        .frontend
        .call_method(
            Some(RELAY),
            session(1).as_str(),
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &()
        )
        .is_err());
    // The backend closes session 2 by itself: the frontend gets `Closed`.
    f.backend
        .as_ref()
        .unwrap()
        .emit_signal(
            None::<&str>,
            session(2).as_str(),
            "org.freedesktop.impl.portal.Session",
            "Closed",
            &(),
        )
        .unwrap();
    // Its own `Closed` is on the bus too: wait for the relay's, from the
    // relay's own connection.
    let relay = f.relay_owner();
    let path = f.wait_for("the relay's Closed", || {
        f.closed
            .try_recv()
            .ok()
            .filter(|(sender, path)| *sender == relay && path.ends_with("/s2"))
    });
    assert_eq!(path.1, session(2));
    // A stranger's `Closed` is not believed: session 3 stays open.
    f.create(3, APP).unwrap();
    let stranger = zbus::blocking::connection::Builder::address(f.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    stranger
        .emit_signal(
            None::<&str>,
            session(3).as_str(),
            "org.freedesktop.impl.portal.Session",
            "Closed",
            &(),
        )
        .unwrap();
    // The stranger's own broadcast reaches the frontend (the bus delivers
    // it), but the relay must not repeat it as its own.
    f.wait_for("the stranger's broadcast", || {
        f.closed
            .try_recv()
            .ok()
            .filter(|(sender, path)| *sender != relay && path.ends_with("/s3"))
    });
    thread::sleep(Duration::from_millis(300));
    let repeated: Vec<_> = f
        .closed
        .try_iter()
        .filter(|(sender, path)| *sender == relay && path.ends_with("/s3"))
        .collect();
    assert!(
        repeated.is_empty(),
        "the relay repeated a stranger's Closed"
    );
    // Session 3 is still open: the frontend can go on with it.
    f.select(3, APP, &[]).unwrap();
}

#[test]
fn sr13_the_control_interface_says_who_is_being_asked() {
    let f = Fixture::start("sr13");
    let apps = f.data_home.join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join(format!("{APP}.desktop")),
        "[Desktop Entry]\nName=Recorder\nIcon=recorder-icon\n",
    )
    .unwrap();
    assert!(f.pending().is_empty());
    *f.held.lock().unwrap() = true;
    f.grant(4242, Remember::Permanent);
    let waiter = f.share_in_background(5, APP);
    // The `SelectSources` row is there for an instant first: wait for the
    // `Start`'s.
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty() && p.iter().all(|r| r.11 == 1))
    });
    // Nothing is remembered for this app yet: no preference to preselect.
    // The request has a name of the relay's own, which is not the bus path of
    // its handle.
    assert_eq!(pending.len(), 1);
    let id = pending[0].9.clone();
    assert!(!id.is_empty() && !id.contains('/'), "{id:?}");
    assert_ne!(id, request(5));
    assert_eq!(
        pending,
        vec![(
            APP.to_string(),
            "Recorder".to_string(),
            "recorder-icon".to_string(),
            true,
            0,
            String::new(),
            String::new(),
            String::new(),
            0,
            id,
            // The default question (a monitor), in the phase of a `Start`.
            1,
            1,
        )]
    );
    // While it waits, the frontend cancels the request: the backend hears it.
    f.frontend
        .call_method(
            Some(RELAY),
            request(5).as_str(),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .unwrap();
    f.wait_for("the backend to hear Close", || {
        f.closes()
            .contains(&format!("request-close {}", request(5)))
            .then_some(())
    });
    *f.held.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
    assert!(f.pending().is_empty());
    // The remembered app is listed with its readable name.
    let remembered = f.wait_for("the remembered app", || {
        Some(f.remembered()).filter(|r| !r.is_empty())
    });
    assert_eq!(remembered[0].0, APP);
    assert_eq!(remembered[0].1, "Recorder");
    assert_eq!(remembered[0].2, "recorder-icon");
}

#[test]
fn sr14_a_pending_request_without_an_app_id_may_not_be_remembered() {
    let f = Fixture::start("sr14");
    *f.held.lock().unwrap() = true;
    let waiter = f.share_in_background(6, "");
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty() && p.iter().all(|r| r.11 == 1))
    });
    assert_eq!(pending.len(), 1);
    let id = pending[0].9.clone();
    assert!(
        !id.is_empty(),
        "an id even for an app that cannot be remembered"
    );
    assert_eq!(
        pending,
        vec![(
            String::new(),
            String::new(),
            String::new(),
            false,
            0,
            String::new(),
            String::new(),
            String::new(),
            0,
            id,
            1,
            1,
        )]
    );
    *f.held.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
}

#[test]
fn sr15_an_unreadable_state_file_means_nothing_is_remembered() {
    let mut f = Fixture::start("sr15");
    let dir = f.state_home.join("hyprnux");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    // Garbage.
    fs::write(f.state_file(), b"{ this is not json").unwrap();
    fs::set_permissions(f.state_file(), fs::Permissions::from_mode(0o600)).unwrap();
    f.restart_relay();
    assert!(f.remembered().is_empty());
    assert_eq!(f.select_only(1, APP, &[]).restore, None);
    // A well-formed file that other users could read is not trusted either.
    f.grant(4242, Remember::Permanent);
    f.share(2, APP, &[]).unwrap();
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP), "the next grant replaced the garbage");
    fs::set_permissions(f.state_file(), fs::Permissions::from_mode(0o644)).unwrap();
    f.restart_relay();
    assert!(f.remembered().is_empty());
    assert_eq!(f.select_only(3, APP, &[]).restore, None);
}

#[test]
fn sr16_a_program_outside_the_list_is_refused_on_the_control_interface() {
    // The relay is started without the debug hook: this test program is not
    // one of the programs it serves.
    let f = Fixture::start_with(
        "sr16",
        Options {
            listed: false,
            ..Options::default()
        },
    );
    // The portal side is not affected: the frontend is served, and the user
    // chose to remember.
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    let before = fs::read_to_string(f.state_file()).unwrap();
    for (member, app) in [
        ("PendingRequests", None),
        ("RememberedApps", None),
        ("Revoke", Some(APP)),
        ("RevokeAll", None),
    ] {
        assert_eq!(
            f.control_refusal(member, app),
            "org.freedesktop.DBus.Error.AccessDenied",
            "{member}"
        );
    }
    // The refused calls changed nothing: the preference is still on disk and
    // the same gesture still replays.
    assert_eq!(fs::read_to_string(f.state_file()).unwrap(), before);
    assert!(f.select_only(2, APP, &[]).restore.is_some());
}

#[test]
fn sr17_the_picker_gets_the_preference_while_the_backend_asks() {
    let mut f = Fixture::start("sr17");
    f.grant(1, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    // A new relay: the same gesture is forgotten, and the preference is read
    // back from the file.
    f.restart_relay();
    *f.held_select.lock().unwrap() = true;
    let waiter = f.share_in_background(2, APP);
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty())
    });
    assert_eq!(pending.len(), 1);
    let row = &pending[0];
    assert_eq!((row.0.as_str(), row.3), (APP, true));
    assert_eq!(
        (row.4, row.5.as_str(), row.6.as_str(), row.7.as_str()),
        (1, "DP-2", "", "DP-2")
    );
    assert!(row.8 > 1_600_000_000, "{}", row.8);
    // The backend is held at `SelectSources`, where xdph shows its picker, and
    // was sent a plain request: the picker is not skipped, the preference is
    // for the user to confirm.
    let select = f.wait_for("the backend's SelectSources", || {
        f.calls("SelectSources")
            .into_iter()
            .find(|c| c.handle == request(2))
    });
    assert_eq!(select.restore, None);
    assert_eq!(select.persist_mode, None);
    assert!(f.calls("Start").iter().all(|c| c.handle != request(2)));
    *f.held_select.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
    assert!(f.pending().is_empty());
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr18_a_replayed_request_shows_no_picker_so_it_is_not_pending() {
    let f = Fixture::start("sr18");
    f.grant(1, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    *f.held_select.lock().unwrap() = true;
    let waiter = f.share_in_background(2, APP);
    let select = f.wait_for("the backend's SelectSources", || {
        f.calls("SelectSources")
            .into_iter()
            .find(|c| c.handle == request(2))
    });
    assert!(select.restore.is_some(), "the same gesture is replayed");
    assert!(f.pending().is_empty());
    *f.held_select.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
}

#[test]
fn sr19_a_file_of_the_first_format_is_not_read_and_is_replaced() {
    let mut f = Fixture::start("sr19");
    let dir = f.state_home.join("hyprnux");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    // The first format kept the backend's restore data.
    fs::write(
        f.state_file(),
        r#"{"version":1,"entries":[{"app_id":"org.example.Recorder","asked_types":3,
            "asked_multiple":false,"target_type":1,"target_name":"DP-2",
            "saved_at":1765324800,"provider":"hyprland","provider_version":3,
            "data":"0001abff"}]}"#,
    )
    .unwrap();
    fs::set_permissions(f.state_file(), fs::Permissions::from_mode(0o600)).unwrap();
    f.restart_relay();
    assert!(f.remembered().is_empty());
    assert_eq!(f.select_only(1, APP, &[]).restore, None);
    // The next "remember" writes the new format, with no restore data.
    f.grant(4242, Remember::Permanent);
    f.share(2, APP, &[]).unwrap();
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP) && text.contains("DP-2"), "{text}");
    for old in ["provider", "0001abff", "asked_types"] {
        assert!(!text.contains(old), "{old} is still on disk: {text}");
    }
}

#[test]
fn sr20_no_app_is_ever_handed_a_restore_token_whatever_it_asked_for() {
    let f = Fixture::start("sr20");
    // One new session per answer.
    let next = std::cell::Cell::new(0u32);
    let answer = |asked: Option<u32>| {
        let n = next.get() + 1;
        next.set(n);
        f.create(n, APP).unwrap();
        let options: Vec<(&str, Value<'static>)> = asked
            .map(|mode| vec![("persist_mode", Value::from(mode))])
            .unwrap_or_default();
        f.select(n, APP, &options).unwrap();
        f.start_call(n, APP).unwrap().1
    };
    // The user ticked "remember" in the picker (the backend says so with
    // restore data and mode 2), or a transient choice (mode 1). An app that
    // asked for nothing, for a transient or for a permanent choice gets no
    // token in any case: its name is forgeable.
    for remember in [Remember::Permanent, Remember::Transient] {
        f.grant(7, remember);
        for asked in [None, Some(0), Some(1), Some(2)] {
            let results = answer(asked);
            assert!(results.contains_key("streams"));
            assert_no_token(&results, &format!("{remember:?} asked {asked:?}"));
        }
    }
    // Whatever the app was told, the relay kept the preference.
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr21_a_host_app_is_asked_again_once_the_gesture_is_over() {
    let f = Fixture::start("sr21");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    assert!(
        f.select_only(2, APP, &[]).restore.is_some(),
        "inside the gesture"
    );
    // The app id of a host app is whatever its caller made it: after the few
    // seconds of one gesture the picker shows again, "remember" or not. The
    // preference stays, for the picker to preselect.
    thread::sleep(PAST_THE_GESTURE);
    f.grant(4343, Remember::Permanent);
    let select = f.select_only(3, APP, &[]);
    assert_eq!(select.restore, None, "{select:?}");
    assert_eq!(select.persist_mode, None);
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr22_the_log_names_no_app_unless_debugging() {
    let mut f = Fixture::start("sr22");
    f.grant(1, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    f.select_only(2, APP, &[]);
    let line = "replaying the same gesture's choice";
    f.wait_for("the replay line", || {
        f.relay_log().contains(line).then_some(())
    });
    assert!(!f.relay_log().contains(APP), "{}", f.relay_log());
    // In debugging mode the id is in the line.
    f.options.debug = true;
    f.restart_relay();
    f.share(3, APP, &[]).unwrap();
    f.select_only(4, APP, &[]);
    f.wait_for("the app id in the log", || {
        f.relay_log().contains(APP).then_some(())
    });
}

// ---- a picker of ours, which always asks the backend for restore data and
// ---- says what the user chose for "remember" through `Answer`

#[test]
fn sr23_an_answer_of_no_keeps_nothing_and_the_gesture_still_serves_the_next_session() {
    let f = Fixture::start("sr23");
    // Our picker always asks the backend for restore data, so the backend
    // answers "remember" whatever the user ticked.
    f.grant(4242, Remember::Permanent);
    let (response, results) = f.share_with_picker(1, APP, &[], Some(false)).unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    // The user said no: nothing listed, nothing on disk.
    assert!(f.remembered().is_empty());
    assert!(!f.state_file().exists());
    // The restore data serves the same gesture, from memory: the next session
    // of the app a moment later is replayed with no picker, and still
    // nothing is written.
    f.grant(4343, Remember::Permanent);
    let select = f.select_only(2, APP, &[]);
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    assert_eq!(select.persist_mode, Some(2));
    assert!(f.pending().is_empty(), "a replay shows no picker");
    f.start_call(2, APP).unwrap();
    assert!(!f.state_file().exists());
    // Then the picker shows again, and nothing is kept for later.
    thread::sleep(PAST_THE_GESTURE);
    let select = f.select_only(3, APP, &[]);
    assert_eq!(select.restore, None, "{select:?}");
    assert_eq!(select.persist_mode, None);
    assert!(f.remembered().is_empty());
    assert!(!f.state_file().exists());
}

#[test]
fn sr24_the_answer_decides_what_is_kept_whatever_the_backend_says() {
    let mut f = Fixture::start("sr24");
    // Yes: the preference is kept when the Start succeeds, and nothing but
    // the app, the kind of source and its name is on disk.
    f.grant(4242, Remember::Permanent);
    f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    assert_eq!(mode_of(&f.state_file()), 0o600);
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP) && text.contains("DP-2"), "{text}");
    for secret in ["token", "hyprland", "restore", "provider", "payload"] {
        assert!(!text.contains(secret), "{secret} is on disk: {text}");
    }
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].0.as_str(), rows[0].3, rows[0].4.as_str()),
        (APP, 1, "DP-2")
    );

    // The next picker is told what was chosen last time, and the user now
    // says no: the preference is erased, from memory and from the file.
    f.restart_relay();
    f.grant(4343, Remember::Permanent);
    let (selecting, id) = f.select_held(2, APP, &[]);
    let row = f
        .pending()
        .into_iter()
        .find(|r| r.9 == id)
        .expect("the request is listed");
    assert_eq!((row.4, row.5.as_str()), (1, "DP-2"));
    f.answer(&id, false).unwrap();
    f.release_select(selecting);
    f.start_call(2, APP).unwrap();
    assert!(f.remembered().is_empty());
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(!text.contains(APP) && !text.contains("DP-2"), "{text}");

    // A yes cannot keep a choice the backend gave nothing to describe (no
    // restore data, no source to name): nothing is kept.
    f.restart_relay();
    f.grant(4444, Remember::No);
    f.share_with_picker(3, APP, &[], Some(true)).unwrap();
    assert!(f.remembered().is_empty());
}

#[test]
fn sr25_an_answer_for_an_unknown_or_answered_request_is_refused_and_changes_nothing() {
    let f = Fixture::start("sr25");
    f.grant(4242, Remember::Permanent);
    let invalid = "org.freedesktop.DBus.Error.InvalidArgs";
    // Nothing is in progress: nothing to answer, whatever the id.
    for id in ["req-1", "", "x"] {
        assert_eq!(f.answer(id, true).unwrap_err().0, invalid, "{id:?}");
    }
    // A request in progress. Its id works; the bus path of its handle, one of
    // the session's, and a made-up id do not.
    let (selecting, id) = f.select_held(1, APP, &[]);
    for bad in [
        request(1),
        session(1),
        "req-999".to_string(),
        id.to_uppercase(),
        String::new(),
    ] {
        assert_eq!(f.answer(&bad, true).unwrap_err().0, invalid, "{bad:?}");
    }
    // The first answer stands. A second, the same or the other, is refused
    // and does not replace it.
    f.answer(&id, false).unwrap();
    for second in [true, false] {
        let (name, message) = f.answer(&id, second).unwrap_err();
        assert_eq!(name, "org.freedesktop.DBus.Error.Failed");
        assert_eq!(message, "this request was already answered");
    }
    f.release_select(selecting);
    f.start_call(1, APP).unwrap();
    assert!(f.remembered().is_empty(), "the first answer, no, stood");
    assert!(!f.state_file().exists());
    // A finished request has nothing to answer either.
    assert_eq!(f.answer(&id, true).unwrap_err().0, invalid);

    // The same goes for another call of the same session: the answer given
    // at `SelectSources` is not replaced at `Start`.
    let other = "org.example.Other";
    let (selecting, first) = f.select_held(2, other, &[]);
    f.answer(&first, true).unwrap();
    f.release_select(selecting);
    *f.held.lock().unwrap() = true;
    let starting = f.start_in_background(2, other);
    let row = f.wait_for("the Start request", || {
        f.pending().into_iter().find(|r| r.0 == other)
    });
    assert_ne!(row.9, first, "a new request has a new id");
    let (name, _) = f.answer(&row.9, false).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.Failed");
    *f.held.lock().unwrap() = false;
    starting.join().unwrap().unwrap();
    let rows = f.remembered();
    assert_eq!(rows.len(), 1, "the first answer, yes, stood");
    assert_eq!(rows[0].0, other);
}

#[test]
fn sr26_a_program_outside_the_list_cannot_answer() {
    let f = Fixture::start_with(
        "sr26",
        Options {
            listed: false,
            ..Options::default()
        },
    );
    f.grant(4242, Remember::Permanent);
    *f.held_select.lock().unwrap() = true;
    let waiter = f.share_in_background(1, APP);
    f.wait_for("the backend's SelectSources", || {
        f.calls("SelectSources")
            .into_iter()
            .find(|c| c.handle == request(1))
    });
    // The relay lists nothing for this program, so it guesses: the relay
    // counts its requests from 1 and this is its first.
    for guess in ["req-1", "req-2"] {
        assert_eq!(
            f.answer(guess, false).unwrap_err().0,
            "org.freedesktop.DBus.Error.AccessDenied",
            "{guess}"
        );
    }
    *f.held_select.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
    // The refused "no" changed nothing: with no answer the backend's rule
    // applies (restore data with persistence means remember).
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP), "{text}");
}

#[test]
fn sr27_no_app_is_ever_handed_a_restore_token_whatever_it_asked_or_the_answer() {
    let f = Fixture::start("sr27");
    // The picker is ours: it always asks the backend for restore data, so
    // the backend always hands it over, with persistence.
    f.grant(7, Remember::Permanent);
    // One app per exchange: the same app a moment later would be the same
    // gesture, replayed with no picker and so with no answer.
    let next = std::cell::Cell::new(0u32);
    let share = |asked: Option<u32>, answer: Option<bool>| {
        let n = next.get() + 1;
        next.set(n);
        let options: Vec<(&str, Value<'static>)> = asked
            .map(|mode| vec![("persist_mode", Value::from(mode))])
            .unwrap_or_default();
        f.share_with_picker(n, &format!("org.example.App{n}"), &options, answer)
            .unwrap()
            .1
    };
    // No app gets a token, whatever it asked for and with a yes, a no, or no
    // answer at all: the restore data the backend gave our picker serves the
    // same gesture and is not for the app, whose name is forgeable. What the
    // answer decides is the preference: yes keeps it, no does not, and with
    // no answer the backend's rule applies (restore data with persistence
    // means remember).
    let mut expected = Vec::new();
    for answer in [Some(true), Some(false), None] {
        for asked in [None, Some(0), Some(1), Some(2)] {
            let results = share(asked, answer);
            assert!(results.contains_key("streams"));
            assert_no_token(&results, &format!("asked {asked:?}, answer {answer:?}"));
            expected.push((
                format!("org.example.App{}", next.get()),
                answer != Some(false),
            ));
        }
    }
    let rows = f.remembered();
    for (app, kept) in expected {
        assert_eq!(rows.iter().any(|r| r.0 == app), kept, "{app}");
    }
}

#[test]
fn sr28_a_cancelled_or_failed_start_drops_the_answer() {
    let mut f = Fixture::start("sr28");
    // An earlier yes left a preference.
    f.grant(4242, Remember::Permanent);
    f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    let before = fs::read_to_string(f.state_file()).unwrap();
    // A new relay: the earlier choice is no longer the same gesture, so the
    // picker shows for the exchanges below (the preference is read again).
    f.restart_relay();
    let other = "org.example.Other";
    let mut n = 1;
    for mode in [StartMode::Cancel, StartMode::Refuse, StartMode::Gone] {
        for answer in [false, true] {
            f.set_mode(mode);
            // An app with a preference: a no that ends in a cancel or a
            // failure erases nothing.
            n += 1;
            let _ = f.share_with_picker(n, APP, &[], Some(answer));
            assert_eq!(
                fs::read_to_string(f.state_file()).unwrap(),
                before,
                "{mode:?} {answer}"
            );
            // An app with none: a yes that ends in a cancel or a failure
            // keeps nothing.
            n += 1;
            let _ = f.share_with_picker(n, other, &[], Some(answer));
            assert_eq!(
                fs::read_to_string(f.state_file()).unwrap(),
                before,
                "{mode:?} {answer}"
            );
            assert!(f.remembered().iter().all(|r| r.0 != other));
        }
    }
    assert_eq!(f.remembered().len(), 1);
}

#[test]
fn sr29_an_app_that_asks_for_persistence_gets_no_token_and_a_yes_keeps_only_the_preference() {
    let f = Fixture::start("sr29");
    f.grant(4242, Remember::Permanent);
    let persist = [("persist_mode", Value::from(2u32))];
    // The app asked for permanent persistence (as OBS does) and the user said
    // yes in a picker of ours: the app gets no restore data and persistence 0.
    let (response, results) = f.share_with_picker(1, APP, &persist, Some(true)).unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    assert_no_token(&results, "asked for persistence, answered yes");
    // What the yes kept is the preference, and nothing that grants access.
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].0.as_str(), rows[0].4.as_str()), (APP, "DP-2"));
    let text = fs::read_to_string(f.state_file()).unwrap();
    for secret in ["token", "hyprland", "restore", "provider", "payload"] {
        assert!(!text.contains(secret), "{secret} is on disk: {text}");
    }
    // The same gesture a moment later is replayed from memory to the backend,
    // and the app still gets no token.
    f.create(2, APP).unwrap();
    f.select(2, APP, &persist).unwrap();
    let select = f.last_call("SelectSources");
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    let (_, results) = f.start_call(2, APP).unwrap();
    assert_no_token(&results, "the same gesture");
    // Past the gesture the picker shows again, with the choice to preselect,
    // and again no token goes back to the app.
    thread::sleep(PAST_THE_GESTURE);
    let (selecting, _) = f.select_held(3, APP, &persist);
    let row = f
        .pending()
        .into_iter()
        .find(|r| r.0 == APP)
        .expect("the picker's request is listed");
    assert_eq!((row.4, row.5.as_str()), (1, "DP-2"), "{row:?}");
    f.release_select(selecting);
    assert_eq!(f.last_call("SelectSources").restore, None);
    let (_, results) = f.start_call(3, APP).unwrap();
    assert_no_token(&results, "past the gesture");
}

#[test]
fn sr30_restore_data_an_app_brings_is_dropped_before_the_backend_and_the_picker_shows() {
    let f = Fixture::start("sr30");
    f.grant(4242, Remember::Permanent);
    // An old token from the portal's permission store (kept from before the
    // relay, or from another backend), brought by an app that asks for
    // persistence.
    let own = [
        ("restore_data", restore_value(1)),
        ("persist_mode", Value::from(2u32)),
    ];
    let (selecting, id) = f.select_held(1, APP, &own);
    // The picker shows: the request is listed for it.
    assert!(f.pending().iter().any(|r| r.0 == APP && r.9 == id));
    f.release_select(selecting);
    let select = f.last_call("SelectSources");
    assert_eq!(select.restore, None, "the app's token reached the backend");
    let (_, results) = f.start_call(1, APP).unwrap();
    assert_no_token(&results, "an app that brought a token");
    // The same gesture is still replayed, from the relay's own data and never
    // the app's.
    let select = f.select_only(2, APP, &own);
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    assert_eq!(select.persist_mode, Some(2));
    // With an empty or malformed app id the token is dropped too, the picker
    // shows, and nothing is learned or replayed.
    for (n, app) in [(3, ""), (4, "../x")] {
        let select = f.select_only(n, app, &own);
        assert_eq!(select.restore, None, "{app:?}: {select:?}");
    }
    assert_eq!(f.remembered().len(), 1);
}

/// An answer to `CreateSession` or `SelectSources` that says nothing about
/// restore data or persistence, with the rest of what the backend put in it.
fn assert_answer_without_token(results: &HashMap<String, OwnedValue>, what: &str) {
    assert!(!results.contains_key("restore_data"), "{what}: {results:?}");
    assert!(!results.contains_key("persist_mode"), "{what}: {results:?}");
    assert!(
        results.contains_key("session_id"),
        "{what}: the rest of the answer must come through: {results:?}"
    );
}

#[test]
fn sr31_a_token_in_a_create_or_select_answer_never_reaches_the_app() {
    let f = Fixture::start("sr31");
    f.grant(1, Remember::No);
    // A backend that puts restore data and permanent persistence in the
    // answers to `CreateSession` and `SelectSources` (xdph does not).
    *f.leak.lock().unwrap() = true;
    let (response, results) = f.create(1, APP).unwrap();
    assert_eq!(response, 0);
    assert_answer_without_token(&results, "CreateSession");
    let (response, results) = f.select(1, APP, &[]).unwrap();
    assert_eq!(response, 0);
    assert_answer_without_token(&results, "SelectSources");
    // The same holds for a request that is the same gesture's replay.
    f.grant(2, Remember::Transient);
    f.start_call(1, APP).unwrap();
    f.create(2, APP).unwrap();
    let (_, results) = f.select(2, APP, &[]).unwrap();
    assert_answer_without_token(&results, "a replayed SelectSources");
    // And the `Start` that follows still says no token, as ever.
    let (_, results) = f.start_call(2, APP).unwrap();
    assert_no_token(&results, "Start after answers that leaked");
}

#[test]
fn sr32_a_frontend_that_goes_away_takes_its_sessions_requests_and_gestures_with_it() {
    const OTHER_APP: &str = "org.example.Other";
    let f = Fixture::start("sr32");
    f.grant(4242, Remember::Transient);
    f.share(1, APP, &[]).unwrap();
    // Another connection that closes is none of the relay's business: the
    // gesture is still there afterwards.
    let stranger = zbus::blocking::connection::Builder::address(f.address.as_str())
        .unwrap()
        .build()
        .unwrap();
    stranger.close().unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(
        f.select_only(2, APP, &[]).restore.is_some(),
        "a stranger leaving cost the gesture"
    );
    // A picker is up for another app, on session 3.
    let (selecting, _) = f.select_held(3, OTHER_APP, &[]);
    assert_eq!(f.pending().len(), 1);

    // The frontend lets go of its name on the bus, as it does when it exits,
    // crashes or is restarted. The relay forgets the request at once, with
    // the sessions and the gesture, and tells the backend, which may dismiss
    // its picker and stop what it was capturing.
    f.frontend.release_name(FRONTEND).unwrap();
    f.wait_for("the request to be forgotten", || {
        f.pending().is_empty().then_some(())
    });
    let mut closes = f.wait_for("the backend to be told", || {
        let closes = f.closes();
        (closes.len() >= 4).then_some(closes)
    });
    let mut expected = vec![
        format!("request-close {}", request(3)),
        format!("session-close {}", session(1)),
        format!("session-close {}", session(2)),
        format!("session-close {}", session(3)),
    ];
    expected.sort();
    closes.sort();
    assert_eq!(closes, expected);
    // The session objects are off the bus too.
    for n in 1..=3 {
        assert!(
            f.frontend
                .call_method(
                    Some(RELAY),
                    session(n).as_str(),
                    Some("org.freedesktop.impl.portal.Session"),
                    "Close",
                    &(),
                )
                .is_err(),
            "session {n} is still exported"
        );
    }

    // The picker that was up returns when the backend lets it go, and the
    // relay lists nothing for it.
    f.release_select(selecting);
    assert!(f.pending().is_empty());

    // A frontend is back (here the same connection takes the name again). It
    // cannot go on with the old sessions, and the gesture of the old one is
    // not replayed for it: the picker shows.
    f.frontend.request_name(FRONTEND).unwrap();
    let (name, description) = f.start_call(1, APP).unwrap_err();
    assert!(name.ends_with("InvalidArgs"), "{name}");
    assert!(description.contains("no such session"), "{description}");
    let select = f.select_only(4, APP, &[]);
    assert_eq!(select.restore, None, "the gesture outlived its frontend");
}

// ---- the picker launcher, run as xdph runs it (a synchronous program that
// ---- prints one line), against a fake shell on the shell's socket

#[test]
fn pk1_a_screen_is_chosen_the_relay_is_told_before_the_line_goes_out() {
    let f = Fixture::start("pk1");
    f.describe_app(APP, "Recorder", "recorder-icon");
    f.grant(4242, Remember::Permanent);
    // xdph holds SelectSources while its picker is up: that is when the
    // launcher runs.
    let (selecting, id) = f.select_held(1, APP, &[("types", Value::from(3u32))]);
    let row = f.pending().into_iter().find(|r| r.9 == id).unwrap();
    assert_eq!((row.10, row.11), (3, 0), "monitor and window, waiting");
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", true);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(ran.stdout, "[SELECTION]r/screen:DP-2\n", "{}", ran.stderr);
    assert_eq!(ran.code, Some(0));
    // What the shell was asked: the app as the relay names it, the question,
    // and the lists exactly as xdph wrote them.
    let request = shell
        .join()
        .unwrap()
        .expect("the launcher reached the shell");
    assert_eq!(request["v"], json!(1));
    assert!(request["id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(request["tokenDefault"], json!(true));
    assert_eq!(request["relay"], json!(true));
    assert_eq!(request["types"], json!(3));
    assert_eq!(
        request["app"],
        json!({"name": "Recorder", "icon": "recorder-icon"})
    );
    assert_eq!(request["remembered"], Json::Null);
    assert_eq!(request["outputs"], json!(OUTPUT_LIST));
    assert_eq!(request["windows"], json!(WINDOW_LIST));
    // The screens with their size, and the workspaces with the screens they
    // are shown on, as the launcher read them.
    assert_eq!(
        request["screens"],
        json!([
            {"name": "DP-2", "x": 0, "y": 0, "width": 2560, "height": 1440},
            {"name": "HDMI-A-1", "x": 2560, "y": 0, "width": 1920, "height": 1080},
        ])
    );
    assert_eq!(
        request["workspaces"],
        json!([
            {"id": 3, "name": "web", "outputs": ["DP-2"]},
            {"id": 11, "name": "chat", "outputs": ["DP-2", "HDMI-A-1"]},
        ])
    );
    // The relay was told BEFORE the line went out: its one answer is taken.
    let (name, message) = f.answer(&id, false).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.Failed");
    assert_eq!(message, "this request was already answered");
    // And it was the user's "yes": the preference is kept when the Start
    // succeeds.
    f.release_select(selecting);
    f.start_call(1, APP).unwrap();
    let rows = f.remembered();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (rows[0].0.as_str(), rows[0].3, rows[0].4.as_str()),
        (APP, 1, "DP-2")
    );
}

#[test]
fn pk2_a_window_is_chosen_and_a_no_keeps_nothing() {
    let f = Fixture::start("pk2");
    f.grant(4242, Remember::Permanent);
    let (selecting, id) = f.select_held(1, APP, &[("types", Value::from(2u32))]);
    let shell = f.serve_shell(|conn| {
        conn.request();
        conn.shown();
        conn.chose("window:42", false);
    });
    let ran = f.run_picker(&Run::new());
    // The flag is for restore data, which serves the same gesture; "remember"
    // is what the answer decided, and it was no.
    assert_eq!(ran.stdout, "[SELECTION]r/window:42\n", "{}", ran.stderr);
    assert_eq!(ran.code, Some(0));
    shell.join().unwrap().unwrap();
    assert_eq!(
        f.answer(&id, true).unwrap_err().0,
        "org.freedesktop.DBus.Error.Failed"
    );
    f.release_select(selecting);
    f.start_call(1, APP).unwrap();
    assert!(f.remembered().is_empty(), "the answer, no, stood");
    assert!(!f.state_file().exists());
}

#[test]
fn pk3_a_cancelled_picker_prints_nothing_and_tells_the_relay_nothing() {
    let f = Fixture::start("pk3");
    let (selecting, id) = f.select_held(1, APP, &[]);
    let shell = f.serve_shell(|conn| {
        conn.request();
        conn.shown();
        conn.cancelled();
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(
        (ran.stdout.as_str(), ran.code),
        ("", Some(0)),
        "{}",
        ran.stderr
    );
    shell.join().unwrap().unwrap();
    // Nobody answered: the request is still open for an answer.
    f.answer(&id, false).unwrap();
    f.release_select(selecting);
}

#[test]
fn pk4_every_way_the_shell_can_fail_runs_the_original_picker_as_it_was_called() {
    let f = Fixture::start("pk4");
    // The stand-in prints its first arguments and a variable: what was
    // handed to the launcher, the arguments and the environment, was handed
    // on as it was.
    let check = |ran: Ran, what: &str| {
        assert_eq!(ran.stdout, original_line(), "{what}: {}", ran.stderr);
        assert_eq!(ran.code, Some(0), "{what}");
    };
    // No socket at all.
    check(f.run_picker(&Run::new()), "no socket");
    // A socket nobody listens on.
    f.stale_shell_socket();
    check(f.run_picker(&Run::new()), "refused");
    // Not the shell on the other end (this program is not quickshell): the
    // launcher says nothing to it.
    let shell = f.serve_shell(|conn| conn.request());
    let ran = f.run_picker(&Run {
        shell_hook: false,
        ..Run::new()
    });
    assert!(ran.stderr.contains("not the shell"), "{}", ran.stderr);
    check(ran, "not the shell");
    assert_eq!(shell.join().unwrap(), Some(Json::Null));
    // No acknowledgement in time: the shell is told to close, then the
    // original runs.
    let shell = f.serve_shell(|conn| (conn.request(), conn.line()));
    check(
        f.run_picker(&Run {
            timeouts: "5000,300,5000",
            ..Run::new()
        }),
        "no acknowledgement",
    );
    let (request, close) = shell.join().unwrap().unwrap();
    assert_eq!(close, json!({"v": 1, "id": request["id"], "close": true}));
    // Busy.
    let shell = f.serve_shell(|conn| {
        conn.request();
        conn.busy();
    });
    check(f.run_picker(&Run::new()), "busy");
    shell.join().unwrap().unwrap();
    // The shell hangs up before it answers, and after it said it shows the
    // request.
    let shell = f.serve_shell(|conn| {
        conn.request();
    });
    check(
        f.run_picker(&Run::new()),
        "closed before the acknowledgement",
    );
    shell.join().unwrap().unwrap();
    let shell = f.serve_shell(|conn| {
        conn.request();
        conn.shown();
    });
    check(f.run_picker(&Run::new()), "closed before the choice");
    shell.join().unwrap().unwrap();
}

#[test]
fn pk5_without_the_relay_the_choice_still_goes_through_without_app_or_remember() {
    // A relay that refuses the launcher (its program is not on the list), and
    // one that is not there at all.
    let refused = Fixture::start_with(
        "pk5a",
        Options {
            listed: false,
            ..Options::default()
        },
    );
    let mut absent = Fixture::start("pk5b");
    absent.relay = None;
    absent.wait_for("the relay to leave the bus", || {
        (!absent.name_has_owner(RELAY)).then_some(())
    });
    for (f, what) in [(&refused, "refused"), (&absent, "absent")] {
        let shell = f.serve_shell(|conn| {
            let request = conn.request();
            conn.shown();
            conn.chose("screen:DP-2", true);
            request
        });
        // No `--allow-token` this time.
        let ran = f.run_picker(&Run::new().args(&[]));
        assert_eq!(
            ran.stdout, "[SELECTION]/screen:DP-2\n",
            "{what}: {}",
            ran.stderr
        );
        assert_eq!(ran.code, Some(0), "{what}");
        assert!(
            ran.stderr.contains("going on without"),
            "{what}: {}",
            ran.stderr
        );
        let request = shell.join().unwrap().unwrap();
        assert_eq!(request["relay"], json!(false), "{what}");
        assert_eq!(request["app"], Json::Null, "{what}");
        assert_eq!(request["remembered"], Json::Null, "{what}");
        assert_eq!(request["types"], json!(0), "{what}");
        assert_eq!(request["tokenDefault"], json!(false), "{what}");
    }
}

#[test]
fn pk6_a_relay_that_refuses_the_answer_gets_no_flag() {
    let f = Fixture::start("pk6");
    f.grant(4242, Remember::Permanent);
    let (selecting, id) = f.select_held(1, APP, &[]);
    // Someone answered first: the one answer of the exchange is taken.
    f.answer(&id, false).unwrap();
    let shell = f.serve_shell(|conn| {
        conn.request();
        conn.shown();
        conn.chose("screen:HDMI-A-1", true);
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(
        ran.stdout, "[SELECTION]/screen:HDMI-A-1\n",
        "{}",
        ran.stderr
    );
    assert_eq!(ran.code, Some(0));
    assert!(
        ran.stderr.contains("did not take the answer"),
        "{}",
        ran.stderr
    );
    shell.join().unwrap().unwrap();
    f.release_select(selecting);
    f.start_call(1, APP).unwrap();
    assert!(f.remembered().is_empty(), "the first answer, no, stood");
}

#[test]
fn pk7_a_target_off_the_lists_or_of_a_kind_not_asked_for_prints_nothing() {
    let f = Fixture::start("pk7");
    // The app asked for a monitor only.
    let (selecting, id) = f.select_held(1, APP, &[("types", Value::from(1u32))]);
    for target in [
        "screen:HDMI-9",
        "screen:dp-2",
        "window:43",
        "window:0x2a",
        "window:-42",
        "window:42abc",
        // A workspace that is not on the list, and the same by its name.
        "workspace:1",
        "workspace:web",
        // A region off its screen, of a screen that is not there, or empty,
        // or with a number that is not plain digits.
        "region:DP-2@0,0,2561,10",
        "region:HDMI-A-1@1,0,1920,1080",
        "region:DP-9@0,0,10,10",
        "region:DP-2@0,0,0,10",
        "region:DP-2@-1,0,10,10",
        "DP-2",
        "",
        // A line feed would let the shell write a second line for xdph.
        "screen:DP-2\n[SELECTION]r/screen:DP-2",
        "screen:DP-2\r",
        // On the list, but not a kind the app asked for.
        "window:42",
    ] {
        let wanted = target.to_string();
        let shell = f.serve_shell(move |conn| {
            conn.request();
            conn.shown();
            conn.chose(&wanted, true);
        });
        let ran = f.run_picker(&Run::new());
        assert_eq!(
            (ran.stdout.as_str(), ran.code),
            ("", Some(1)),
            "{target:?}: {}",
            ran.stderr
        );
        shell.join().unwrap().unwrap();
    }
    // The relay was never told anything: its answer is still open.
    f.answer(&id, true).unwrap();
    f.release_select(selecting);
}

#[test]
fn pk15_a_region_or_a_workspace_is_chosen_and_printed_in_xdphs_own_form() {
    let f = Fixture::start("pk15");
    f.describe_app(APP, "Recorder", "recorder-icon");
    f.grant(4242, Remember::No);
    // Monitors asked for: a part of a screen and a workspace are screen
    // content, and both are on offer. So they are for virtual sources.
    for (n, types, chosen, line) in [
        (
            1,
            1u32,
            "region:HDMI-A-1@100,50,640,480",
            "[SELECTION]r/region:HDMI-A-1@100,50,640,480\n",
        ),
        (
            2,
            4,
            "region:DP-2@0,0,2560,1440",
            "[SELECTION]r/region:DP-2@0,0,2560,1440\n",
        ),
        (3, 1, "workspace:11", "[SELECTION]r/workspace-id:11\n"),
        // xdph's own word for it, read the same and printed the same.
        (4, 5, "workspace-id:3", "[SELECTION]r/workspace-id:3\n"),
    ] {
        let (selecting, _) = f.select_held(n, APP, &[("types", Value::from(types))]);
        let shell = f.serve_shell(move |conn| {
            conn.request();
            conn.shown();
            conn.chose(chosen, false);
        });
        let ran = f.run_picker(&Run::new());
        assert_eq!(ran.stdout, line, "{chosen}: {}", ran.stderr);
        assert_eq!(ran.code, Some(0));
        shell.join().unwrap().unwrap();
        f.release_select(selecting);
        f.start_call(n, APP).unwrap();
    }
}

#[test]
fn pk16_an_app_that_asked_for_windows_only_is_given_neither_a_region_nor_a_workspace() {
    let f = Fixture::start("pk16");
    let (selecting, id) = f.select_held(1, APP, &[("types", Value::from(2u32))]);
    for target in ["region:DP-2@0,0,10,10", "workspace:3", "workspace-id:3"] {
        let wanted = target.to_string();
        let shell = f.serve_shell(move |conn| {
            conn.request();
            conn.shown();
            conn.chose(&wanted, true);
        });
        let ran = f.run_picker(&Run::new());
        assert_eq!(
            (ran.stdout.as_str(), ran.code),
            ("", Some(1)),
            "{target}: {}",
            ran.stderr
        );
        shell.join().unwrap().unwrap();
    }
    // The relay was told nothing: its answer is still open.
    f.answer(&id, true).unwrap();
    f.release_select(selecting);
}

#[test]
fn pk17_without_a_workspace_list_there_is_no_workspace_and_the_screens_still_work() {
    let f = Fixture::start("pk17");
    let (selecting, _) = f.select_held(1, APP, &[("types", Value::from(1u32))]);
    // An xdph that has no workspace variable: the picker still runs the
    // shell, with an empty list, and a workspace answer is no choice.
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("workspace:3", false);
        request
    });
    let ran = f.run_picker(&Run::new().without_workspaces());
    assert_eq!(
        (ran.stdout.as_str(), ran.code),
        ("", Some(1)),
        "{}",
        ran.stderr
    );
    let request = shell.join().unwrap().unwrap();
    assert_eq!(request["workspaces"], json!([]));
    assert_eq!(request["outputs"], json!(OUTPUT_LIST));
    // And with the variable there but empty, the same.
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", false);
        request
    });
    let ran = f.run_picker(&Run {
        workspaces: Some(""),
        ..Run::new()
    });
    assert_eq!(ran.stdout, "[SELECTION]r/screen:DP-2\n", "{}", ran.stderr);
    assert_eq!(shell.join().unwrap().unwrap()["workspaces"], json!([]));
    f.release_select(selecting);
}

#[test]
fn pk8_without_a_choice_in_time_the_shell_is_told_to_close_and_nothing_is_printed() {
    let f = Fixture::start("pk8");
    let (selecting, id) = f.select_held(1, APP, &[]);
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        (request, conn.line())
    });
    let ran = f.run_picker(&Run {
        timeouts: "5000,5000,600",
        ..Run::new()
    });
    // Not the original picker either: a second picker would be a second
    // window for the person to deal with.
    assert_eq!(
        (ran.stdout.as_str(), ran.code),
        ("", Some(1)),
        "{}",
        ran.stderr
    );
    let (request, close) = shell.join().unwrap().unwrap();
    assert_eq!(close, json!({"v": 1, "id": request["id"], "close": true}));
    f.answer(&id, true).unwrap();
    f.release_select(selecting);
}

#[test]
fn pk9_with_no_original_picker_nothing_is_printed_and_it_fails() {
    let f = Fixture::start("pk9");
    let ran = f.run_picker(&Run {
        original: PathBuf::from("/nonexistent/hyprland-share-picker"),
        ..Run::new()
    });
    assert_eq!(
        (ran.stdout.as_str(), ran.code),
        ("", Some(1)),
        "{}",
        ran.stderr
    );
    assert!(ran.stderr.contains("nothing is shared"), "{}", ran.stderr);
}

#[test]
fn pk10_the_launcher_names_no_app_or_window_unless_debugging() {
    let f = Fixture::start("pk10");
    f.describe_app(APP, "Recorder", "recorder-icon");
    f.grant(4242, Remember::No);
    for (n, debug) in [(1, false), (2, true)] {
        // A window is among what the app asked for.
        let (selecting, _) = f.select_held(n, APP, &[("types", Value::from(3u32))]);
        let shell = f.serve_shell(|conn| {
            conn.request();
            conn.shown();
            conn.chose("window:42", true);
        });
        let ran = f.run_picker(&Run {
            debug,
            ..Run::new()
        });
        assert_eq!(ran.stdout, "[SELECTION]r/window:42\n", "{}", ran.stderr);
        shell.join().unwrap().unwrap();
        for secret in [APP, "Recorder", "window:42", "DP-2", "kitty"] {
            let named = debug && matches!(secret, "Recorder" | "window:42");
            assert_eq!(
                ran.stderr.contains(secret),
                named,
                "debug {debug}, {secret}: {}",
                ran.stderr
            );
        }
        f.release_select(selecting);
        f.start_call(n, APP).unwrap();
    }
}

#[test]
fn pk11_the_shell_is_told_what_the_user_chose_last_time() {
    let mut f = Fixture::start("pk11");
    f.grant(1, Remember::Permanent);
    f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    // A new relay forgets the same gesture and reads the preference back.
    f.restart_relay();
    let (selecting, _) = f.select_held(2, APP, &[]);
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:HDMI-A-1", false);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(
        ran.stdout, "[SELECTION]r/screen:HDMI-A-1\n",
        "{}",
        ran.stderr
    );
    let request = shell.join().unwrap().unwrap();
    assert_eq!(
        request["remembered"],
        json!({"kind": "screen", "id": "DP-2", "windowClass": ""})
    );
    // The user chose differently and said no: the preference goes.
    f.release_select(selecting);
    f.start_call(2, APP).unwrap();
    assert!(f.remembered().is_empty());
}

#[test]
fn pk12_a_start_in_progress_is_not_a_request_a_picker_is_for() {
    let f = Fixture::start("pk12");
    *f.held.lock().unwrap() = true;
    let waiter = f.share_in_background(5, APP);
    let row = f.wait_for("the Start", || f.pending().into_iter().find(|r| r.11 == 1));
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", true);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(ran.stdout, "[SELECTION]/screen:DP-2\n", "{}", ran.stderr);
    let request = shell.join().unwrap().unwrap();
    assert_eq!(request["app"], Json::Null);
    assert_eq!(request["relay"], json!(false));
    // Nothing was answered for the Start: its answer is still open.
    f.answer(&row.9, false).unwrap();
    *f.held.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
}

/// The apps and their phases in `PendingRequests`, the oldest request first.
fn phases_of(f: &Fixture) -> Vec<(String, u32)> {
    f.pending().into_iter().map(|r| (r.0, r.11)).collect()
}

/// The frontend closes the request of session `n`.
fn close_request(f: &Fixture, n: u32) {
    f.frontend
        .call_method(
            Some(RELAY),
            request(n).as_str(),
            Some("org.freedesktop.impl.portal.Request"),
            "Close",
            &(),
        )
        .unwrap();
}

#[test]
fn pk13_a_request_that_comes_while_another_is_asked_waits_and_is_never_taken_for_it() {
    const OTHER_APP: &str = "org.example.Other";
    let mut f = Fixture::start("pk13");
    f.describe_app(APP, "Recorder", "recorder-icon");
    f.describe_app(OTHER_APP, "Streamer", "streamer-icon");
    f.grant(4242, Remember::Permanent);
    // The recorder has a preference, the streamer none.
    f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    f.restart_relay();

    // The streamer is being asked (xdph's picker is up for it) when the
    // recorder's request arrives. The recorder waits for its turn: the backend
    // is not sent its request, and the relay lists it as queued (phase 2).
    let (first, first_id) = f.select_held(3, OTHER_APP, &[]);
    let (second, second_id) = f.select_behind(4, APP, &[]);
    assert_eq!(
        phases_of(&f),
        vec![(OTHER_APP.to_string(), 0), (APP.to_string(), 2)]
    );
    assert!(
        f.calls("SelectSources")
            .iter()
            .all(|c| c.handle != request(4)),
        "the backend was sent the request that waits"
    );

    // The picker xdph runs is for the streamer: its card names the streamer
    // and carries no preselection (the recorder's preference is not its).
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", true);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(ran.stdout, "[SELECTION]r/screen:DP-2\n", "{}", ran.stderr);
    let streamer_card = shell.join().unwrap().unwrap();
    assert_eq!(
        streamer_card["app"],
        json!({"name": "Streamer", "icon": "streamer-icon"})
    );
    assert_eq!(streamer_card["remembered"], Json::Null);
    // The answer landed on the streamer's request. The recorder's, which is
    // not being asked, takes none.
    let (name, message) = f.answer(&first_id, false).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.Failed");
    assert_eq!(message, "this request was already answered");
    let (name, message) = f.answer(&second_id, false).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.Failed");
    assert_eq!(message, "this request is not being asked yet");

    // The streamer's request ends; the turn goes to the recorder, whose
    // request reaches the backend now.
    f.release_select(first);
    f.start_call(3, OTHER_APP).unwrap();
    f.wait_for("the recorder's turn", || {
        let listed = f
            .pending()
            .into_iter()
            .any(|r| r.9 == second_id && r.11 == 0);
        let sent = f
            .calls("SelectSources")
            .iter()
            .any(|c| c.handle == request(4));
        (listed && sent).then_some(())
    });
    // Its picker is for it: the recorder's name and its own preference, not
    // the streamer's.
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:HDMI-A-1", false);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(
        ran.stdout, "[SELECTION]r/screen:HDMI-A-1\n",
        "{}",
        ran.stderr
    );
    let recorder_card = shell.join().unwrap().unwrap();
    assert_eq!(
        recorder_card["app"],
        json!({"name": "Recorder", "icon": "recorder-icon"})
    );
    assert_eq!(
        recorder_card["remembered"],
        json!({"kind": "screen", "id": "DP-2", "windowClass": ""})
    );
    // The recorder's "no" landed on the recorder: its preference is erased
    // and the streamer's yes stands.
    f.release_behind(4, second);
    f.start_call(4, APP).unwrap();
    let kept: Vec<_> = f.remembered().into_iter().map(|r| r.0).collect();
    assert_eq!(kept, vec![OTHER_APP.to_string()]);
    assert!(f.pending().is_empty());
}

#[test]
fn pk14_a_request_closed_while_it_waits_never_reaches_the_backend_and_holds_nobody_up() {
    const SECOND: &str = "org.example.Second";
    const THIRD: &str = "org.example.Third";
    let f = Fixture::start("pk14");
    let (first, _) = f.select_held(1, APP, &[]);
    let (second, _) = f.select_behind(2, SECOND, &[]);
    let (third, third_id) = f.select_behind(3, THIRD, &[]);
    assert_eq!(
        phases_of(&f),
        vec![
            (APP.to_string(), 0),
            (SECOND.to_string(), 2),
            (THIRD.to_string(), 2)
        ]
    );

    // The frontend closes the second while it waits: its call returns, the
    // backend never heard of it and is told nothing, and the third is still
    // behind the first.
    close_request(&f, 2);
    second.join().unwrap().unwrap();
    assert_eq!(
        phases_of(&f),
        vec![(APP.to_string(), 0), (THIRD.to_string(), 2)]
    );
    assert!(f
        .calls("SelectSources")
        .iter()
        .all(|c| c.handle != request(2)));
    assert!(f.closes().is_empty(), "{:?}", f.closes());

    // The frontend closes the one being asked: the backend is told, and the
    // request stays listed as the one asked until the backend lets it go (a
    // picker may still be up for it), so the third does not take its place.
    close_request(&f, 1);
    f.wait_for("the backend to hear Close", || {
        f.closes()
            .contains(&format!("request-close {}", request(1)))
            .then_some(())
    });
    assert_eq!(
        phases_of(&f),
        vec![(APP.to_string(), 0), (THIRD.to_string(), 2)]
    );
    // The backend lets it go: the third gets the turn, though the second was
    // closed before it, and is sent to the backend.
    f.release_select(first);
    f.wait_for("the third's turn", || {
        let listed = f
            .pending()
            .into_iter()
            .any(|r| r.9 == third_id && r.11 == 0);
        let sent = f
            .calls("SelectSources")
            .iter()
            .any(|c| c.handle == request(3));
        (listed && sent).then_some(())
    });
    assert!(f
        .calls("SelectSources")
        .iter()
        .all(|c| c.handle != request(2)));
    f.release_behind(3, third);
    assert!(f.pending().is_empty());
}

/// Like [`close_request`], for a request the relay may not have exported yet:
/// tried again until the relay has.
fn close_when_exported(f: &Fixture, n: u32) {
    f.wait_for("the relay to export the request", || {
        f.frontend
            .call_method(
                Some(RELAY),
                request(n).as_str(),
                Some("org.freedesktop.impl.portal.Request"),
                "Close",
                &(),
            )
            .ok()
            .map(|_| ())
    });
}

/// The line the relay logs when it replays a choice.
const REPLAY_LINE: &str = "replaying the same gesture's choice";

#[test]
fn pk18_a_replay_waits_for_its_turn_and_is_never_with_the_backend_beside_another_request() {
    const OTHER_APP: &str = "org.example.Other";
    let f = Fixture::start("pk18");
    f.describe_app(OTHER_APP, "Streamer", "streamer-icon");
    // The recorder has just chosen: its choice is the same gesture's, kept
    // for a few seconds.
    f.grant(4242, Remember::Transient);
    f.share(1, APP, &[]).unwrap();

    // The streamer is being asked (xdph's picker is up for it) when the
    // recorder's next session comes inside the gesture. Its choice is
    // replayed, so no picker shows for it and it has no row, but the backend
    // must not have two `SelectSources` at once: the replay waits.
    let (first, first_id) = f.select_held(3, OTHER_APP, &[]);
    f.create(4, APP).unwrap();
    f.held_handles.lock().unwrap().push(request(4));
    let replay = f.select_in_background(4, APP, &[]);
    f.wait_for("the replay's decision", || {
        f.relay_log().contains(REPLAY_LINE).then_some(())
    });
    // Nothing is left to wait for once the relay has decided: give it the
    // time to send the call, were it to send it.
    thread::sleep(Duration::from_millis(400));
    assert!(
        f.calls("SelectSources")
            .iter()
            .all(|c| c.handle != request(4)),
        "the backend was sent a replay while another request was asked"
    );
    assert_eq!(phases_of(&f), vec![(OTHER_APP.to_string(), 0)]);

    // The picker xdph runs is for the streamer, whose row is the only one in
    // the choice phase: its card names the streamer, and the answer lands on
    // its request.
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", true);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(ran.stdout, "[SELECTION]r/screen:DP-2\n", "{}", ran.stderr);
    let card = shell.join().unwrap().unwrap();
    assert_eq!(
        card["app"],
        json!({"name": "Streamer", "icon": "streamer-icon"})
    );
    let (_, message) = f.answer(&first_id, false).unwrap_err();
    assert_eq!(message, "this request was already answered");

    // The streamer's request ends: the replay has the turn and reaches the
    // backend now, as a replay (the gesture's restore data, persist mode 2).
    f.release_select(first);
    f.start_call(3, OTHER_APP).unwrap();
    let call = f.wait_for("the replay's turn", || {
        f.calls("SelectSources")
            .into_iter()
            .find(|c| c.handle == request(4))
    });
    assert_eq!(token_in(&call), Some(4242), "{call:?}");
    assert_eq!(call.persist_mode, Some(2));

    // While the replay is with the backend nothing is listed, so a launcher
    // that xdph ran for it would find no row: it never gets the streamer's
    // (gone) or any other request's.
    assert!(f.pending().is_empty());
    let shell = f.serve_shell(|conn| {
        let request = conn.request();
        conn.shown();
        conn.chose("screen:DP-2", false);
        request
    });
    let ran = f.run_picker(&Run::new());
    assert_eq!(ran.stdout, "[SELECTION]/screen:DP-2\n", "{}", ran.stderr);
    let card = shell.join().unwrap().unwrap();
    assert_eq!(card["app"], Json::Null);
    assert_eq!(card["relay"], json!(false));

    // The backend lets the replay go and the exchange ends. The backend was
    // sent the requests one after the other, in the order they came.
    f.release_behind(4, replay);
    f.start_call(4, APP).unwrap();
    assert!(f.pending().is_empty());
    let sent: Vec<_> = f
        .calls("SelectSources")
        .into_iter()
        .map(|c| c.handle)
        .collect();
    assert_eq!(sent, vec![request(1), request(3), request(4)]);
}

#[test]
fn pk19_a_replay_closed_while_it_waits_never_reaches_the_backend_and_holds_nobody_up() {
    const OTHER_APP: &str = "org.example.Other";
    const THIRD: &str = "org.example.Third";
    let f = Fixture::start("pk19");
    f.grant(4242, Remember::Transient);
    f.share(1, APP, &[]).unwrap();
    // The streamer is being asked, the recorder's replay waits behind it and
    // a third request comes behind both.
    let (first, _) = f.select_held(3, OTHER_APP, &[]);
    f.create(4, APP).unwrap();
    let replay = f.select_in_background(4, APP, &[]);
    f.wait_for("the replay's decision", || {
        f.relay_log().contains(REPLAY_LINE).then_some(())
    });
    let (third, third_id) = f.select_behind(5, THIRD, &[]);
    assert_eq!(
        phases_of(&f),
        vec![(OTHER_APP.to_string(), 0), (THIRD.to_string(), 2)]
    );

    // The frontend closes the replay while it waits: its call returns, the
    // backend never heard of it and is told nothing.
    close_when_exported(&f, 4);
    replay.join().unwrap().unwrap();
    assert!(f
        .calls("SelectSources")
        .iter()
        .all(|c| c.handle != request(4)));
    assert!(f.closes().is_empty(), "{:?}", f.closes());
    assert_eq!(
        phases_of(&f),
        vec![(OTHER_APP.to_string(), 0), (THIRD.to_string(), 2)]
    );

    // The streamer's request ends: the third has the turn, though the replay
    // was ahead of it, and is sent to the backend.
    f.release_select(first);
    f.wait_for("the third's turn", || {
        let listed = f
            .pending()
            .into_iter()
            .any(|r| r.9 == third_id && r.11 == 0);
        let sent = f
            .calls("SelectSources")
            .iter()
            .any(|c| c.handle == request(5));
        (listed && sent).then_some(())
    });
    assert!(f
        .calls("SelectSources")
        .iter()
        .all(|c| c.handle != request(4)));
    f.release_behind(5, third);
    assert!(f.pending().is_empty());
}

// ---- the relay empties the restore tokens the portal stored, once

fn store_with(tokens: &'static [&'static str], fail: StoreFail) -> Options {
    Options {
        store: Some(StoreSetup { tokens, fail }),
        ..Options::default()
    }
}

#[test]
fn pg1_the_tokens_the_portal_stored_are_deleted_once_and_a_marker_says_so() {
    let mut f = Fixture::start_with(
        "pg1",
        store_with(&["tok-secret-a", "tok-secret-b"], StoreFail::Nothing),
    );
    f.wait_for("the marker", || f.purge_marker().exists().then_some(()));
    assert!(f.store_tokens().is_empty());
    assert_eq!(
        f.store_calls(),
        vec![
            "List screencast",
            "Delete screencast tok-secret-a",
            "Delete screencast tok-secret-b"
        ]
    );
    assert_eq!(mode_of(&f.purge_marker()), 0o600);
    // The log says how many went and names none.
    f.wait_for("the log line", || {
        f.relay_log()
            .contains("forgot 2 restore token")
            .then_some(())
    });
    assert!(!f.relay_log().contains("tok-secret"), "{}", f.relay_log());
    // A token the portal stores afterwards is not the relay's business, and
    // a new start does not purge again.
    f.store_state
        .lock()
        .unwrap()
        .tokens
        .push("tok-later".to_string());
    f.restart_relay();
    thread::sleep(Duration::from_millis(500));
    assert_eq!(f.store_tokens(), vec!["tok-later"]);
    assert_eq!(f.store_calls().len(), 3, "{:?}", f.store_calls());
}

#[test]
fn pg2_an_entry_that_will_not_go_does_not_keep_the_others_and_the_next_start_tries_again() {
    let mut f = Fixture::start_with(
        "pg2",
        store_with(
            &["tok-a", "stubborn", "tok-b"],
            StoreFail::Delete("stubborn"),
        ),
    );
    f.wait_for("the failure to be logged", || {
        f.relay_log()
            .contains("could not empty the stored restore tokens")
            .then_some(())
    });
    assert_eq!(f.store_tokens(), vec!["stubborn"]);
    assert!(!f.purge_marker().exists());
    // The relay serves all the while.
    f.share(1, APP, &[]).unwrap();
    // The next start tries again, and this time the entry goes.
    f.store_state.lock().unwrap().fail = StoreFail::Nothing;
    f.restart_relay();
    f.wait_for("the marker", || f.purge_marker().exists().then_some(()));
    assert!(f.store_tokens().is_empty());
}

#[test]
fn pg3_a_store_that_fails_or_is_not_there_never_keeps_the_relay_from_serving() {
    for (name, store) in [
        (
            "pg3a",
            Some(StoreSetup {
                tokens: &["tok-a"],
                fail: StoreFail::List,
            }),
        ),
        ("pg3b", None),
    ] {
        let f = Fixture::start_with(
            name,
            Options {
                store,
                ..Options::default()
            },
        );
        f.wait_for("the failure to be logged", || {
            f.relay_log()
                .contains("will retry at the next start")
                .then_some(())
        });
        assert!(!f.purge_marker().exists(), "{name}");
        f.share(1, APP, &[]).unwrap();
        if store.is_some() {
            assert_eq!(f.store_tokens(), vec!["tok-a"], "{name}");
            assert_eq!(f.store_calls(), vec!["List screencast"], "{name}");
        }
    }
}

#[test]
fn pg4_a_table_that_does_not_exist_means_nothing_was_stored() {
    let f = Fixture::start_with("pg4", store_with(&[], StoreFail::NoTable));
    f.wait_for("the marker", || f.purge_marker().exists().then_some(()));
    f.wait_for("the log line", || {
        f.relay_log()
            .contains("no restore token was stored by the portal")
            .then_some(())
    });
    assert_eq!(f.store_calls(), vec!["List screencast"]);
}

// ---- the relay's journal of what the backend did not take (debug mode)

/// A session is open, the backend leaves the bus, then the frontend lets go
/// of its name: the relay's `Close` for the session has nowhere to go.
fn lose_the_backend_then_the_frontend(f: &Fixture) {
    f.share(1, APP, &[]).unwrap();
    f.backend
        .as_ref()
        .expect("a backend")
        .release_name(BACKEND)
        .unwrap();
    f.wait_for("the backend to leave the bus", || {
        (!f.name_has_owner(BACKEND)).then_some(())
    });
    f.frontend.release_name(FRONTEND).unwrap();
}

#[test]
fn sr33_in_debug_mode_the_relay_says_when_the_backend_did_not_take_a_close() {
    let f = Fixture::start_with(
        "sr33",
        Options {
            debug: true,
            ..Options::default()
        },
    );
    lose_the_backend_then_the_frontend(&f);
    f.wait_for("the failure to be journaled", || {
        f.relay_log()
            .contains("the backend did not take the Close of a session")
            .then_some(())
    });
}

#[test]
fn sr34_without_debug_mode_that_failure_is_not_journaled() {
    let f = Fixture::start("sr34");
    lose_the_backend_then_the_frontend(&f);
    // Long enough for the relay to have tried.
    thread::sleep(Duration::from_millis(700));
    assert!(
        !f.relay_log().contains("did not take the Close"),
        "{}",
        f.relay_log()
    );
}

#[test]
fn sr35_a_refused_answer_and_an_unticked_stock_picker_erase_no_preference() {
    let mut f = Fixture::start_with(
        "sr35",
        Options {
            listed: false,
            ..Options::default()
        },
    );
    // xdph's own picker, with "remember" ticked: the preference is written.
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    let kept = fs::read_to_string(f.state_file()).unwrap();
    assert!(kept.contains(APP) && kept.contains("DP-2"), "{kept}");

    // A new relay, and the same app is asked again. The caller is not one the
    // relay lets in, so its `no` is refused; the backend then returns no
    // restore data, as it does for a picker that was told nothing (and for
    // xdph's own, unticked). Nobody said no: the preference stays.
    f.restart_relay();
    f.grant(4343, Remember::No);
    *f.held_select.lock().unwrap() = true;
    let waiter = f.share_in_background(2, APP);
    f.wait_for("the backend's SelectSources", || {
        f.calls("SelectSources")
            .into_iter()
            .find(|c| c.handle == request(2))
    });
    assert_eq!(
        f.answer("req-1", false).unwrap_err().0,
        "org.freedesktop.DBus.Error.AccessDenied"
    );
    *f.held_select.lock().unwrap() = false;
    waiter.join().unwrap().unwrap();
    assert_eq!(fs::read_to_string(f.state_file()).unwrap(), kept);
}

/// The entries of the state file, read as JSON.
fn state_entries(f: &Fixture) -> Vec<Json> {
    let text = fs::read_to_string(f.state_file()).unwrap();
    let file: Json = serde_json::from_str(&text).unwrap();
    assert_eq!(file["version"], 2, "{text}");
    file["entries"].as_array().unwrap().clone()
}

#[test]
fn sr36_a_region_is_kept_as_a_screen_and_a_rectangle_and_replayed_for_a_question_on_monitors() {
    let mut f = Fixture::start("sr36");
    f.grant_virtual(4242, Remember::Permanent, Payload::Region);
    let (response, results) = f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    assert_eq!(response, 0);
    assert_no_token(&results, "a region");

    // The file says which screen and which rectangle, and nothing that grants
    // access.
    assert_eq!(mode_of(&f.state_file()), 0o600);
    let entries = state_entries(&f);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["target_type"], 4);
    assert_eq!(entries[0]["target_output"], "DP-2");
    assert_eq!(entries[0]["target_class"], "");
    assert_eq!(entries[0]["target_rect"], json!([10, 20, 300, 200]));
    let text = fs::read_to_string(f.state_file()).unwrap();
    for secret in ["token", "hyprland", "restore", "provider", "payload"] {
        assert!(!text.contains(secret), "{secret} is on disk: {text}");
    }
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].0.as_str(),
            rows[0].3,
            rows[0].4.as_str(),
            rows[0].5.as_str()
        ),
        (APP, 3, "DP-2", "10,20,300,200")
    );

    // The same question a moment later is the same gesture, even though the
    // source is a region and the question was about monitors.
    f.grant_virtual(4343, Remember::Permanent, Payload::Region);
    let select = f.select_only(2, APP, &[]);
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    let (response, results) = f.start_call(2, APP).unwrap();
    assert_eq!(response, 0);
    assert_no_token(&results, "a replayed region");

    // After a restart nothing is replayed, and the picker is told the screen
    // and the rectangle of last time.
    f.restart_relay();
    let (selecting, id) = f.select_held(3, APP, &[]);
    let row = f
        .pending()
        .into_iter()
        .find(|r| r.9 == id)
        .expect("the request is listed");
    assert_eq!(
        (row.4, row.5.as_str(), row.6.as_str(), row.7.as_str()),
        (3, "DP-2", "10,20,300,200", "DP-2 10,20,300,200")
    );
    f.release_select(selecting);
    f.start_call(3, APP).unwrap();
}

#[test]
fn sr37_a_workspace_is_kept_by_its_name_and_never_by_an_id() {
    let mut f = Fixture::start("sr37");
    let virtual_only = [("types", Value::from(4u32))];
    f.grant_virtual(777, Remember::Permanent, Payload::Workspace);
    f.share_with_picker(1, APP, &virtual_only, Some(true))
        .unwrap();
    let entries = state_entries(&f);
    assert_eq!(entries.len(), 1);
    let keys: std::collections::BTreeSet<&str> = entries[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "app_id",
            "saved_at",
            "target_class",
            "target_name",
            "target_output",
            "target_type"
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<&str>>(),
        "a workspace adds no key: {entries:?}"
    );
    assert_eq!(entries[0]["target_type"], 4);
    assert_eq!(entries[0]["target_name"], "web");
    assert_eq!(entries[0]["target_output"], "");
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].3,
            rows[0].4.as_str(),
            rows[0].5.as_str(),
            rows[0].6.as_str()
        ),
        (4, "", "", "web")
    );

    // The same question is the same gesture; another question is asked again.
    assert_eq!(token_in(&f.select_only(2, APP, &virtual_only)), Some(777));
    assert_eq!(f.select_only(3, APP, &[]).restore, None);

    // After a restart the picker is told the name.
    f.restart_relay();
    let (selecting, id) = f.select_held(4, APP, &virtual_only);
    let row = f
        .pending()
        .into_iter()
        .find(|r| r.9 == id)
        .expect("the request is listed");
    assert_eq!(
        (
            row.4,
            row.5.as_str(),
            row.6.as_str(),
            row.7.as_str(),
            row.10
        ),
        (4, "", "", "web", 4)
    );
    f.release_select(selecting);
    f.start_call(4, APP).unwrap();
}

#[test]
fn sr38_a_region_answers_a_question_on_monitors_or_virtual_sources_and_never_one_on_windows_only() {
    let f = Fixture::start("sr38");
    f.grant_virtual(5, Remember::Permanent, Payload::Region);
    // Windows only, and a question with no type at all: a region is not an
    // answer to either, so nothing is kept and nothing is replayed.
    for (n, types) in [(1, 2u32), (2, 0)] {
        let options = [("types", Value::from(types))];
        let (response, _) = f.share(n, APP, &options).unwrap();
        assert_eq!(response, 0);
        assert!(f.remembered().is_empty(), "types {types}");
        assert_eq!(f.select_only(n + 10, APP, &options).restore, None);
    }
    // Monitors and windows asked for: it is one of the screens' content.
    f.share(3, APP, &[("types", Value::from(3u32))]).unwrap();
    let rows = f.remembered();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].3, rows[0].5.as_str()), (3, "10,20,300,200"));
}

#[test]
fn sr39_a_file_written_before_regions_and_workspaces_is_read_in_full() {
    let mut f = Fixture::start("sr39");
    let dir = f.state_home.join("hyprnux");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    // The format as it was, a monitor and a window, plus entries of the
    // virtual kind: a workspace and a region with its rectangle, and what an
    // older relay could have left for a region, which has none.
    fs::write(
        f.state_file(),
        r#"{"version":2,"entries":[
            {"app_id":"org.example.A","target_type":1,"target_output":"DP-2",
             "target_class":"","target_name":"DP-2","saved_at":1765324800},
            {"app_id":"org.example.B","target_type":2,"target_output":"",
             "target_class":"firefox","target_name":"firefox","saved_at":1765324700},
            {"app_id":"org.example.C","target_type":4,"target_output":"DP-2",
             "target_class":"","target_name":"DP-2 10,20,300,200",
             "target_rect":[10,20,300,200],"saved_at":1765324600},
            {"app_id":"org.example.D","target_type":4,"target_output":"DP-2",
             "target_class":"","target_name":"DP-2","saved_at":1765324500},
            {"app_id":"org.example.E","target_type":4,"target_output":"",
             "target_class":"","target_name":"web","saved_at":1765324400}]}"#,
    )
    .unwrap();
    fs::set_permissions(f.state_file(), fs::Permissions::from_mode(0o600)).unwrap();
    f.restart_relay();
    let rows: Vec<_> = f
        .remembered()
        .into_iter()
        .map(|r| (r.0, r.3, r.4, r.5, r.6))
        .collect();
    let row = |app: &str, kind: u32, output: &str, class: &str, name: &str| {
        (
            app.to_string(),
            kind,
            output.to_string(),
            class.to_string(),
            name.to_string(),
        )
    };
    assert_eq!(
        rows,
        vec![
            row("org.example.A", 1, "DP-2", "", "DP-2"),
            row("org.example.B", 2, "", "firefox", "firefox"),
            row(
                "org.example.C",
                3,
                "DP-2",
                "10,20,300,200",
                "DP-2 10,20,300,200"
            ),
            row("org.example.E", 4, "", "", "web"),
        ],
        "the region with no rectangle is the only one left out"
    );
    // The next write is the same format: version 2, nothing to migrate.
    f.grant(1, Remember::Permanent);
    f.share_with_picker(1, APP, &[], Some(true)).unwrap();
    assert_eq!(state_entries(&f).len(), 5);
}

#[test]
fn pk18_the_shell_is_told_the_region_or_the_workspace_the_user_chose_last_time() {
    let mut f = Fixture::start("pk18");
    for (n, payload, types, remembered, chosen, line) in [
        (
            1,
            Payload::Region,
            1u32,
            json!({"kind": "region", "output": "DP-2", "rect": [10, 20, 300, 200]}),
            "screen:HDMI-A-1",
            "[SELECTION]r/screen:HDMI-A-1\n",
        ),
        (
            3,
            Payload::Workspace,
            4,
            json!({"kind": "workspace", "name": "web"}),
            "workspace:11",
            "[SELECTION]r/workspace-id:11\n",
        ),
    ] {
        let options = [("types", Value::from(types))];
        f.grant_virtual(1, Remember::Permanent, payload);
        f.share_with_picker(n, APP, &options, Some(true)).unwrap();
        // A new relay forgets the same gesture and reads the preference back.
        f.restart_relay();
        let (selecting, _) = f.select_held(n + 1, APP, &options);
        let shell = f.serve_shell(move |conn| {
            let request = conn.request();
            conn.shown();
            conn.chose(chosen, false);
            request
        });
        let ran = f.run_picker(&Run::new());
        assert_eq!(ran.stdout, line, "{}", ran.stderr);
        let request = shell.join().unwrap().unwrap();
        assert_eq!(request["remembered"], remembered);
        // The workspaces and the screens the launcher read are in the same
        // request, for the shell to choose among.
        assert_eq!(request["workspaces"][0]["name"], "web");
        f.release_select(selecting);
        f.start_call(n + 1, APP).unwrap();
    }
}

// ---- the `types` an app did not give, or gave as 0

/// The options of a `SelectSources` that says `types` (`None`: says nothing
/// about it).
fn types_option(said: Option<u32>) -> Vec<(&'static str, Value<'static>)> {
    said.map(|types| ("types", Value::from(types)))
        .into_iter()
        .collect()
}

/// One run of the launcher for a request of its own app, with a shell that
/// chooses `chosen`: what the shell was sent, and what the launcher did. The
/// relay's request is let go the way the choice left it: an answered one goes
/// on to its `Start`, one the launcher refused still has its answer open.
fn launcher_run(f: &Fixture, n: u32, said: Option<u32>, chosen: &'static str) -> (Json, Ran) {
    // An app of its own each time: the same app asking the same question
    // within five seconds would be answered from memory, with no picker.
    let app = format!("org.example.Matrix{n}");
    let (selecting, id) = f.select_held(n, &app, &types_option(said));
    let shell = f.serve_shell(move |conn| {
        let request = conn.request();
        conn.shown();
        conn.chose(chosen, false);
        request
    });
    let ran = f.run_picker(&Run::new());
    let request = shell.join().unwrap().unwrap();
    if ran.stdout.is_empty() {
        f.answer(&id, true).unwrap();
        f.release_select(selecting);
    } else {
        f.release_select(selecting);
        f.start_call(n, &app).unwrap();
    }
    (request, ran)
}

#[test]
fn pk19_without_the_relay_every_kind_is_allowed_and_the_shell_is_sent_a_zero() {
    let mut f = Fixture::start("pk19");
    f.relay = None;
    f.wait_for("the relay to leave the bus", || {
        (!f.name_has_owner(RELAY)).then_some(())
    });
    // The launcher does not know what the app asked for: like xdph's own
    // picker, it takes any choice that is on the lists.
    for (chosen, line) in [
        ("screen:DP-2", "[SELECTION]/screen:DP-2\n"),
        ("window:42", "[SELECTION]/window:42\n"),
        (
            "region:DP-2@0,0,100,100",
            "[SELECTION]/region:DP-2@0,0,100,100\n",
        ),
        ("workspace:11", "[SELECTION]/workspace-id:11\n"),
    ] {
        let shell = f.serve_shell(move |conn| {
            let request = conn.request();
            conn.shown();
            conn.chose(chosen, false);
            request
        });
        let ran = f.run_picker(&Run::new());
        assert_eq!(ran.stdout, line, "{chosen}: {}", ran.stderr);
        assert_eq!(ran.code, Some(0), "{chosen}");
        let request = shell.join().unwrap().unwrap();
        assert_eq!(request["types"], json!(0), "{chosen}");
        assert_eq!(request["relay"], json!(false), "{chosen}");
    }
}

#[test]
fn pk20_with_the_relay_no_types_and_a_zero_both_read_as_monitors() {
    let f = Fixture::start("pk20");
    f.grant(4242, Remember::No);
    // What the app said about `types`, the mask the shell is sent, and
    // whether a screen, a window, a region and a workspace may be chosen. An
    // app that says nothing asks for the default, monitors; a 0 is no mask and
    // reads the same.
    let cases: [(Option<u32>, u32, [bool; 4]); 6] = [
        (None, 1, [true, false, true, true]),
        (Some(0), 1, [true, false, true, true]),
        (Some(1), 1, [true, false, true, true]),
        (Some(2), 2, [false, true, false, false]),
        (Some(3), 3, [true, true, true, true]),
        (Some(4), 4, [false, false, true, true]),
    ];
    let targets = [
        ("screen:DP-2", "[SELECTION]r/screen:DP-2\n"),
        ("window:42", "[SELECTION]r/window:42\n"),
        (
            "region:DP-2@0,0,100,100",
            "[SELECTION]r/region:DP-2@0,0,100,100\n",
        ),
        ("workspace:11", "[SELECTION]r/workspace-id:11\n"),
    ];
    let mut n = 0;
    for (said, sent, allowed) in cases {
        for ((chosen, line), allowed) in targets.into_iter().zip(allowed) {
            n += 1;
            let what = format!("types {said:?}, {chosen}");
            let (request, ran) = launcher_run(&f, n, said, chosen);
            assert_eq!(request["types"], json!(sent), "{what}");
            let (stdout, code) = if allowed { (line, 0) } else { ("", 1) };
            assert_eq!(
                (ran.stdout.as_str(), ran.code),
                (stdout, Some(code)),
                "{what}: {}",
                ran.stderr
            );
        }
    }
}

#[test]
fn sr40_a_request_with_no_types_lists_monitors_and_a_zero_or_unknown_mask_lists_none() {
    let f = Fixture::start("sr40");
    // The `types` the app said and what the relay lists for its request.
    for (n, said, listed) in [
        (1, None, 1),
        (2, Some(0), 0),
        (3, Some(1), 1),
        (4, Some(2), 2),
        (5, Some(3), 3),
        (6, Some(4), 4),
        (7, Some(8), 0),
        (8, Some(9), 0),
    ] {
        // An app of its own each time: no answer from memory, no picker skipped.
        let app = format!("org.example.Rows{n}");
        let (selecting, id) = f.select_held(n, &app, &types_option(said));
        let row = f
            .pending()
            .into_iter()
            .find(|r| r.9 == id)
            .expect("the request is listed");
        assert_eq!((row.10, row.11), (listed, 0), "types {said:?}");
        f.release_select(selecting);
        f.start_call(n, &app).unwrap();
    }
}

#[test]
fn sr41_a_choice_for_a_question_with_no_types_is_kept_like_one_for_monitors() {
    let f = Fixture::start("sr41");
    // The `types` the app said, whether a monitor the backend gave is kept
    // for it, and whether a region or a workspace (a virtual source) is. A 0
    // is no mask: nothing fits it, so nothing is kept.
    let cases: [(Option<u32>, bool, bool); 6] = [
        (None, true, true),
        (Some(0), false, false),
        (Some(1), true, true),
        (Some(2), false, false),
        (Some(3), true, true),
        (Some(4), false, true),
    ];
    let mut n = 0;
    for (payload, name) in [
        (Payload::Monitor, "Monitor"),
        (Payload::Region, "Region"),
        (Payload::Workspace, "Workspace"),
    ] {
        match payload {
            Payload::Monitor => f.grant(7, Remember::Permanent),
            _ => f.grant_virtual(7, Remember::Permanent, payload),
        }
        let mut expected = Vec::new();
        for (i, (said, monitor_kept, virtual_kept)) in cases.into_iter().enumerate() {
            n += 1;
            let app = format!("org.example.{name}{i}");
            f.share(n, &app, &types_option(said)).unwrap();
            let kept = if payload == Payload::Monitor {
                monitor_kept
            } else {
                virtual_kept
            };
            if kept {
                expected.push(app);
            }
        }
        let mut kept: Vec<String> = f
            .remembered()
            .into_iter()
            .map(|r| r.0)
            .filter(|app| app.starts_with(&format!("org.example.{name}")))
            .collect();
        kept.sort();
        expected.sort();
        assert_eq!(kept, expected, "{name}");
    }
}
