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
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

use hyprnux_appearance::testing::ScratchDir;
use zbus::blocking::{Connection, MessageIterator};
use zbus::interface;
use zbus::zvariant::{Array, ObjectPath, OwnedValue, StructureBuilder, Value};
use zbus::{message, MatchRule};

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

type Reply = (u32, HashMap<String, OwnedValue>);
/// A D-Bus error: its name and its message.
type Failure = (String, String);
/// A row of `PendingRequests`: app id, name, icon, remember allowed, then the
/// preference (kind, output, window class, readable name, date), then the
/// relay's own id for the request.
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
}

impl Default for Options {
    fn default() -> Self {
        Self {
            backend: true,
            listed: true,
            debug: false,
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

#[derive(Clone, Copy, Debug)]
enum StartMode {
    Grant {
        token: u64,
        remember: Remember,
        source_type: u32,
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
    let mut payload: HashMap<String, Value<'static>> = HashMap::new();
    payload.insert("output".to_string(), Value::from("DP-2".to_string()));
    payload.insert("token".to_string(), Value::from(token));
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
        while *self.held_select.lock().unwrap() && Instant::now() < deadline {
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
                        results.insert("restore_data".to_string(), owned(restore_value(token)));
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
    fail_create: Arc<Mutex<bool>>,
    leak: Arc<Mutex<bool>>,
    /// How the relay is started, now and after a restart.
    options: Options,
    frontend: Connection,
    /// Every `Session.Closed` the frontend hears, as (sender, path). The
    /// bus delivers broadcasts from the backend and from strangers too, so a
    /// test says whose it wants.
    closed: Receiver<(String, String)>,
    // Dropped in declaration order: the relay is reaped before the bus, and
    // both before the folder they work in is removed.
    relay: Option<Reap>,
    backend: Option<Connection>,
    _bus: Reap,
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
        }));
        let held = Arc::new(Mutex::new(false));
        let held_select = Arc::new(Mutex::new(false));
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
            fail_create,
            leak,
            options,
            frontend,
            closed,
            relay: None,
            backend,
            _bus: bus,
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
                command.env(TEST_CALLER_ENV, std::env::current_exe().unwrap());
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
        let frontend = self.frontend.clone();
        let app_id = app.to_string();
        let options: HashMap<String, Value<'static>> = options
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let selecting = thread::spawn(move || {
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
        });
        let row = self.wait_for("the picker's request", || {
            self.pending().into_iter().find(|r| r.0 == app)
        });
        (selecting, row.9)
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
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty())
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
        Some(f.pending()).filter(|p| !p.is_empty())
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
