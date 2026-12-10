//! End-to-end: the real relay binary on a PRIVATE dbus-daemon, between a fake
//! portal frontend (owns `org.freedesktop.portal.Desktop`) and a fake backend
//! (owns `org.freedesktop.impl.portal.desktop.hyprland`, the name xdph has).
//! Nothing here touches the user's session bus or the real portals: the bus
//! address is handed only to the child process and to this test's own
//! connections, and every state and data folder is a scratch folder.
//!
//! What it cannot prove: how the real xdph and the real frontend behave.
//! The fake backend only keeps the contract the interface XML states.

use std::collections::HashMap;
use std::fs;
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

type Reply = (u32, HashMap<String, OwnedValue>);
/// A D-Bus error: its name and its message.
type Failure = (String, String);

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
    fail_create: Arc<Mutex<bool>>,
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
        Ok((0, HashMap::new()))
    }

    async fn select_sources(
        &self,
        handle: ObjectPath<'_>,
        session_handle: ObjectPath<'_>,
        app_id: &str,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<Reply> {
        self.record("SelectSources", &handle, &session_handle, app_id, &options);
        Ok((0, HashMap::new()))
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
    fail_create: Arc<Mutex<bool>>,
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
        Self::start_with(name, true)
    }

    fn start_with(name: &str, with_backend: bool) -> Self {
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
        let fail_create = Arc::new(Mutex::new(false));
        let backend = with_backend.then(|| {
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
                        fail_create: fail_create.clone(),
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
            fail_create,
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
            let mut child = Reap(
                Command::new(env!("CARGO_BIN_EXE_xdg-desktop-portal-hyprnux-screencast"))
                    .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
                    .env("HOME", &self.root)
                    .env("XDG_STATE_HOME", &self.state_home)
                    .env("XDG_DATA_HOME", &self.data_home)
                    .env("XDG_DATA_DIRS", self.root.join("sysdata"))
                    .spawn()
                    .expect("the relay must start"),
            );
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if self
                    .frontend
                    .call_method(Some(RELAY), PATH, Some(CONTROL), "RememberedApps", &())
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

    // -- the relay's control interface --

    fn pending(&self) -> Vec<(String, String, String, bool)> {
        self.frontend
            .call_method(Some(RELAY), PATH, Some(CONTROL), "PendingRequests", &())
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn remembered(&self) -> Vec<(String, String, String, u32, String, i64)> {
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
}

/// The token the backend found in the `restore_data` it was sent.
fn token_in(call: &Call) -> Option<u64> {
    call.restore.flatten()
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
    let f = Fixture::start_with("sr3", false);
    let (name, _) = f.create(1, APP).unwrap_err();
    assert!(
        name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner"),
        "{name}"
    );
    assert!(!f.state_file().exists());
    assert!(f.remembered().is_empty());
}

#[test]
fn sr4_a_remembered_choice_is_written_private_and_replayed_after_a_restart() {
    let mut f = Fixture::start("sr4");
    f.grant(4242, Remember::Permanent);
    // A fresh choice: the backend's answer goes back to the frontend as it is.
    let (_, results) = f.share(1, APP, &[]).unwrap();
    assert!(results.contains_key("restore_data"), "{results:?}");
    assert_eq!(
        results
            .get("persist_mode")
            .and_then(|v| u32::try_from(v.clone()).ok()),
        Some(2)
    );
    // The relay kept the grant: the file is 0600 in a 0700 folder.
    assert_eq!(mode_of(&f.state_file()), 0o600);
    assert_eq!(mode_of(f.state_file().parent().unwrap()), 0o700);
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(text.contains(APP) && text.contains("hyprland"), "{text}");
    assert!(
        !text.contains("token"),
        "the payload is opaque (hex), never plain: {text}"
    );
    assert_eq!(f.remembered().len(), 1);
    assert_eq!(f.remembered()[0].0, APP);
    assert_eq!(f.remembered()[0].3, 1, "a monitor");
    assert_eq!(f.remembered()[0].4, "DP-2");

    // Another session of the same app a moment later: replayed.
    f.grant(4343, Remember::Permanent);
    let select = f.select_only(2, APP, &[]);
    assert_eq!(token_in(&select), Some(4242), "{select:?}");
    assert_eq!(select.persist_mode, Some(2));
    // The app asked for no persistence: a replay is not allowed to promise
    // it any, whatever the backend answered.
    let (response, results) = f.start_call(2, APP).unwrap();
    assert_eq!(response, 0);
    assert!(results.contains_key("streams"));
    assert!(!results.contains_key("restore_data"), "{results:?}");
    assert!(!results.contains_key("persist_mode"), "{results:?}");

    // After a restart nothing is in memory: the file brings it back.
    f.restart_relay();
    f.grant(4444, Remember::No);
    let select = f.select_only(3, APP, &[]);
    assert!(
        select.restore.is_some(),
        "replayed from the file: {select:?}"
    );
    assert_eq!(token_in(&select), Some(4343), "the rotated data was kept");
    // The app asked for permanent persistence itself: the answer says so.
    f.restart_relay();
    f.grant(4545, Remember::Permanent);
    f.create(4, APP).unwrap();
    f.select(4, APP, &[("persist_mode", Value::from(2u32))])
        .unwrap();
    let (_, results) = f.start_call(4, APP).unwrap();
    assert_eq!(
        results
            .get("persist_mode")
            .and_then(|v| u32::try_from(v.clone()).ok()),
        Some(2)
    );
    assert!(results.contains_key("restore_data"));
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
    // An app that brings restore data of its own is forwarded untouched.
    let own = restore_value(1);
    let select = f.select_only(
        12,
        APP,
        &[("restore_data", own), ("persist_mode", Value::from(1u32))],
    );
    assert_eq!(token_in(&select), Some(1), "the app's own data, not ours");
    assert_eq!(select.persist_mode, Some(1));
}

#[test]
fn sr8_a_refused_replay_is_forgotten_and_the_picker_shows_next_time() {
    let mut f = Fixture::start("sr8");
    f.grant(4242, Remember::Permanent);
    f.share(1, APP, &[]).unwrap();
    f.restart_relay();
    // Replayed from the file, and the backend refuses (the target is gone).
    f.set_mode(StartMode::Refuse);
    f.create(2, APP).unwrap();
    f.select(2, APP, &[]).unwrap();
    assert!(f.last_call("SelectSources").restore.is_some());
    let (name, _) = f.start_call(2, APP).unwrap_err();
    assert_eq!(name, "org.freedesktop.DBus.Error.AccessDenied");
    assert!(f.remembered().is_empty());
    let text = fs::read_to_string(f.state_file()).unwrap();
    assert!(!text.contains(APP), "{text}");
    assert_eq!(f.select_only(3, APP, &[]).restore, None);

    // Same when the replay ends in a cancel.
    f.grant(4242, Remember::Permanent);
    f.share(4, APP, &[]).unwrap();
    f.restart_relay();
    f.set_mode(StartMode::Cancel);
    f.share(5, APP, &[]).unwrap();
    assert!(f.remembered().is_empty());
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
    let frontend = f.frontend.clone();
    let waiter = thread::spawn(move || {
        let handle = ObjectPath::try_from(request(5)).unwrap();
        let session = ObjectPath::try_from(session(5)).unwrap();
        let options: HashMap<String, Value<'_>> = HashMap::new();
        let create = (&handle, &session, APP, &options);
        frontend
            .call_method(Some(RELAY), PATH, Some(SC), "CreateSession", &create)
            .unwrap();
        frontend
            .call_method(Some(RELAY), PATH, Some(SC), "SelectSources", &create)
            .unwrap();
        frontend
            .call_method(
                Some(RELAY),
                PATH,
                Some(SC),
                "Start",
                &(&handle, &session, APP, "", &options),
            )
            .map(|_| ())
    });
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty())
    });
    assert_eq!(
        pending,
        vec![(
            APP.to_string(),
            "Recorder".to_string(),
            "recorder-icon".to_string(),
            true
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
    let frontend = f.frontend.clone();
    let waiter = thread::spawn(move || {
        let handle = ObjectPath::try_from(request(6)).unwrap();
        let session = ObjectPath::try_from(session(6)).unwrap();
        let options: HashMap<String, Value<'_>> = HashMap::new();
        let body = (&handle, &session, "", &options);
        frontend
            .call_method(Some(RELAY), PATH, Some(SC), "CreateSession", &body)
            .unwrap();
        frontend
            .call_method(Some(RELAY), PATH, Some(SC), "SelectSources", &body)
            .unwrap();
        frontend
            .call_method(
                Some(RELAY),
                PATH,
                Some(SC),
                "Start",
                &(&handle, &session, "", "", &options),
            )
            .map(|_| ())
    });
    let pending = f.wait_for("a pending request", || {
        Some(f.pending()).filter(|p| !p.is_empty())
    });
    assert_eq!(
        pending,
        vec![(String::new(), String::new(), String::new(), false)]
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
