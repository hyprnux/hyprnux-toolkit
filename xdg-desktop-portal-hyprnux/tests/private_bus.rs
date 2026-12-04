//! End-to-end: the real daemon binary on a PRIVATE dbus-daemon. Nothing here
//! touches the user's session bus: the bus address is handed only to the
//! child processes and to this test's own connection, and every config,
//! state and data directory lives in a scratch folder of its own
//! (`ScratchDir`), removed when the fixture is dropped.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use hyprnux_appearance::testing::ScratchDir;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprnux";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.impl.portal.Settings";
const NS: &str = "org.freedesktop.appearance";
const FROZEN_NOW: &str = "2026-06-21T12:00:00Z";

type All = HashMap<String, HashMap<String, OwnedValue>>;
type Signal = (String, String, OwnedValue);

/// A child process killed and reaped when dropped, so a panic anywhere in
/// [`Fixture::start`] leaves no dbus-daemon or daemon behind.
struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Fixture {
    config_home: PathBuf,
    state_home: PathBuf,
    // Dropped in declaration order: the daemon is reaped before its bus, and
    // both before the folder they work in is removed.
    daemon: Reap,
    bus: Reap,
    client: Connection,
    signals: Receiver<Signal>,
    _scratch: ScratchDir,
}

impl Fixture {
    /// `user_appearance`: the user tier's content at start; `None` leaves
    /// `$XDG_CONFIG_HOME/hyprnux` absent altogether.
    fn start(name: &str, user_appearance: Option<&str>) -> Self {
        let scratch = ScratchDir::new(name);
        let root = scratch.path().to_path_buf();
        let config_home = root.join("config");
        let state_home = root.join("state");
        let data_home = root.join("data");
        for dir in [&config_home, &state_home, &data_home] {
            fs::create_dir_all(dir).unwrap();
        }
        if let Some(content) = user_appearance {
            let dir = config_home.join("hyprnux");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("appearance.json"), content).unwrap();
        }

        // A hermetic bus: no service activation, no system config, and an
        // abstract socket (a path under the scratch folder can overflow sun_path).
        let conf = root.join("bus.conf");
        fs::write(
            &conf,
            format!(
                "<busconfig><type>session</type><listen>unix:abstract=hyprnux-portal-test-{}-{name}</listen>\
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

        let daemon = Reap(
            Command::new(env!("CARGO_BIN_EXE_xdg-desktop-portal-hyprnux"))
                .env("DBUS_SESSION_BUS_ADDRESS", &address)
                .env("HOME", &root)
                .env("XDG_CONFIG_HOME", &config_home)
                .env("XDG_STATE_HOME", &state_home)
                .env("XDG_DATA_HOME", &data_home)
                .env("HYPRNUX_DAYNIGHT_NOW", FROZEN_NOW)
                .env("TZ", "UTC")
                .env_remove("HYPRNUX_PALETTE_FILE")
                .spawn()
                .expect("daemon must start"),
        );

        let client = zbus::blocking::connection::Builder::address(address.as_str())
            .unwrap()
            .build()
            .unwrap();
        let mut fixture_client = Some(client);
        // Bounded wait for the daemon to own its name.
        let deadline = Instant::now() + Duration::from_secs(15);
        let client = loop {
            let c = fixture_client.take().unwrap();
            if c.call_method(
                Some(BUS_NAME),
                PATH,
                Some(IFACE),
                "ReadAll",
                &(Vec::<String>::new(),),
            )
            .is_ok()
            {
                break c;
            }
            assert!(
                Instant::now() < deadline,
                "daemon never appeared on the bus"
            );
            thread::sleep(Duration::from_millis(50));
            fixture_client = Some(c);
        };

        let proxy = Proxy::new(&client, BUS_NAME, PATH, IFACE).unwrap();
        let iterator = proxy.receive_signal("SettingChanged").unwrap();
        let (tx, signals) = mpsc::channel();
        thread::spawn(move || {
            for message in iterator {
                if let Ok(body) = message.body().deserialize::<Signal>() {
                    if tx.send(body).is_err() {
                        break;
                    }
                }
            }
        });

        Self {
            config_home,
            state_home,
            bus,
            daemon,
            client,
            signals,
            _scratch: scratch,
        }
    }

    fn read_all(&self, patterns: &[&str]) -> All {
        let patterns: Vec<String> = patterns.iter().map(|p| p.to_string()).collect();
        self.client
            .call_method(Some(BUS_NAME), PATH, Some(IFACE), "ReadAll", &(patterns,))
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    }

    fn appearance_file(&self) -> PathBuf {
        self.config_home.join("hyprnux").join("appearance.json")
    }

    fn palette_file(&self) -> PathBuf {
        self.state_home.join("hyprnux").join("palette.json")
    }

    fn accent(&self) -> OwnedValue {
        self.read_all(&[])[NS]["accent-color"].try_clone().unwrap()
    }

    /// Everything that arrives within `window`.
    fn signals_within(&self, window: Duration) -> Vec<Signal> {
        let deadline = Instant::now() + window;
        let mut got = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.signals.recv_timeout(left) {
                Ok(signal) => got.push(signal),
                Err(_) => break,
            }
        }
        got
    }

    /// First signal, waiting up to 10 s, then everything else that follows
    /// within a short settle window.
    fn signals_after_change(&self) -> Vec<Signal> {
        let first = self
            .signals
            .recv_timeout(Duration::from_secs(10))
            .expect("expected a SettingChanged signal");
        let mut all = vec![first];
        all.extend(self.signals_within(Duration::from_millis(500)));
        all
    }

    fn scheme(&self) -> u32 {
        let all = self.read_all(&[]);
        u32::try_from(all[NS]["color-scheme"].try_clone().unwrap()).unwrap()
    }
}

/// Write-then-rename, like every real writer of appearance.json.
fn write_atomic(path: &Path, content: &str) {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).unwrap();
    fs::rename(&tmp, path).unwrap();
}

fn theme(mode: &str) -> String {
    format!("{{\"theme\":\"{mode}\"}}")
}

fn keys_of(signals: &[Signal], key: &str) -> Vec<u32> {
    signals
        .iter()
        .filter(|(ns, k, _)| ns == NS && k == key)
        .filter_map(|(_, _, v)| u32::try_from(v.try_clone().ok()?).ok())
        .collect()
}

#[test]
fn read_all_has_the_four_keys_with_the_right_types() {
    let f = Fixture::start("pb1", Some(&theme("dark")));
    let all = f.read_all(&["org.freedesktop.*"]);
    let ns = &all[NS];
    assert_eq!(ns.len(), 4);
    assert_eq!(
        u32::try_from(ns["color-scheme"].try_clone().unwrap()).unwrap(),
        1
    );
    let (r, g, b) = <(f64, f64, f64)>::try_from(ns["accent-color"].try_clone().unwrap()).unwrap();
    for channel in [r, g, b] {
        assert!((0.0..=1.0).contains(&channel));
    }
    assert!(u32::try_from(ns["contrast"].try_clone().unwrap()).is_ok());
    assert!(u32::try_from(ns["reduced-motion"].try_clone().unwrap()).is_ok());

    // Every pattern flavour.
    assert_eq!(f.read_all(&[]).len(), 2);
    assert_eq!(f.read_all(&[NS]).len(), 1);
    let gnome = f.read_all(&["org.gnome.*"]);
    assert_eq!(
        String::try_from(
            gnome["org.gnome.desktop.wm.preferences"]["button-layout"]
                .try_clone()
                .unwrap()
        )
        .unwrap(),
        ":maximize,close"
    );

    // The interface version property, spelled lowercase.
    let version: u32 = Proxy::new(&f.client, BUS_NAME, PATH, IFACE)
        .unwrap()
        .get_property("version")
        .unwrap();
    assert_eq!(version, 2);
}

#[test]
fn read_is_a_single_variant_and_unknown_keys_are_not_found() {
    let f = Fixture::start("pb2", Some(&theme("dark")));
    let reply = f
        .client
        .call_method(
            Some(BUS_NAME),
            PATH,
            Some(IFACE),
            "Read",
            &(NS, "color-scheme"),
        )
        .unwrap();
    assert_eq!(reply.body().signature().to_string(), "v");
    // Exactly one variant layer: `v` holding a `u`, not a `v` holding a `v`.
    let body = reply.body();
    let value: Value = body.deserialize().unwrap();
    assert!(matches!(value, Value::U32(1)), "got {value:?}");

    let accent_reply = f
        .client
        .call_method(
            Some(BUS_NAME),
            PATH,
            Some(IFACE),
            "Read",
            &(NS, "accent-color"),
        )
        .unwrap();
    let accent_body = accent_reply.body();
    let accent: Value = accent_body.deserialize().unwrap();
    assert_eq!(accent.value_signature().to_string(), "(ddd)");

    for (ns, key) in [
        ("org.gnome.desktop.interface", "color-scheme"),
        (NS, "nope"),
    ] {
        let err = f
            .client
            .call_method(Some(BUS_NAME), PATH, Some(IFACE), "Read", &(ns, key))
            .unwrap_err();
        match err {
            zbus::Error::MethodError(name, _, _) => {
                assert_eq!(name.as_str(), "org.freedesktop.portal.Error.NotFound")
            }
            other => panic!("expected NotFound, got {other:?}"),
        }
    }
}

#[test]
fn atomic_theme_rewrite_emits_one_color_scheme_change() {
    let f = Fixture::start("pb3", Some(&theme("dark")));
    assert_eq!(f.scheme(), 1);
    write_atomic(&f.appearance_file(), &theme("light"));
    let signals = f.signals_after_change();
    assert_eq!(keys_of(&signals, "color-scheme"), vec![2], "{signals:?}");
    // Nothing but the keys that really changed.
    for (ns, key, _) in &signals {
        assert_eq!(ns, NS);
        assert!(
            key == "color-scheme" || key == "accent-color",
            "unexpected {key}"
        );
    }
    assert_eq!(f.scheme(), 2);
}

#[test]
fn window_controls_side_change_emits_the_button_layout() {
    let f = Fixture::start("pb9", Some(&theme("dark")));
    write_atomic(
        &f.appearance_file(),
        r#"{"theme":"dark","windowControlsSide":"left"}"#,
    );
    let signals = f.signals_after_change();
    let layouts: Vec<_> = signals
        .iter()
        .filter(|(ns, k, _)| ns == "org.gnome.desktop.wm.preferences" && k == "button-layout")
        .filter_map(|(_, _, v)| String::try_from(v.try_clone().ok()?).ok())
        .collect();
    assert_eq!(layouts, ["close,maximize:"], "{signals:?}");
    assert_eq!(signals.len(), 1, "{signals:?}");
}

#[test]
fn identical_rewrite_emits_nothing() {
    let f = Fixture::start("pb4", Some(&theme("dark")));
    write_atomic(&f.appearance_file(), &theme("dark"));
    assert!(f.signals_within(Duration::from_millis(800)).is_empty());
    // Same meaning, different bytes: still nothing.
    write_atomic(&f.appearance_file(), "{ \"theme\": \"dark\" }\n");
    assert!(f.signals_within(Duration::from_millis(800)).is_empty());
    assert_eq!(f.scheme(), 1);
}

#[test]
fn invalid_json_keeps_the_values_and_recovers() {
    let f = Fixture::start("pb5", Some(&theme("dark")));
    let before = f.read_all(&[]);
    write_atomic(&f.appearance_file(), "{ this is not json");
    assert!(f.signals_within(Duration::from_millis(800)).is_empty());
    let after = f.read_all(&[]);
    assert_eq!(before[NS]["color-scheme"], after[NS]["color-scheme"]);
    assert_eq!(f.scheme(), 1);
    // A non-object is just as invalid.
    write_atomic(&f.appearance_file(), "[1, 2]");
    assert!(f.signals_within(Duration::from_millis(800)).is_empty());
    // Fixing the file is seen.
    write_atomic(&f.appearance_file(), &theme("light"));
    let signals = f.signals_after_change();
    assert_eq!(keys_of(&signals, "color-scheme"), vec![2]);
}

#[test]
fn broken_palette_keeps_the_wallpaper_accent() {
    let f = Fixture::start(
        "pb8",
        Some(r#"{"theme":"dark","colorScheme":{"source":"wallpaper"}}"#),
    );
    let without_palette = f.accent();
    fs::create_dir_all(f.palette_file().parent().unwrap()).unwrap();
    let scheme = r##"{"primary":"#d0342c","onPrimary":"#ffffff"}"##;
    write_atomic(
        &f.palette_file(),
        &format!(r#"{{"version":1,"source":"wallpaper","light":{scheme},"dark":{scheme}}}"#),
    );
    let signals = f.signals_after_change();
    assert!(
        signals
            .iter()
            .any(|(ns, k, _)| ns == NS && k == "accent-color"),
        "{signals:?}"
    );
    let from_palette = f.accent();
    assert_ne!(from_palette, without_palette);
    // Valid JSON, wrong shape: the palette is kept, not dropped.
    write_atomic(&f.palette_file(), r#"{"version":1,"light":{}}"#);
    assert!(f.signals_within(Duration::from_millis(800)).is_empty());
    assert_eq!(f.accent(), from_palette);
}

#[test]
fn appearance_dir_created_after_start_is_still_seen() {
    let f = Fixture::start("pb6", None);
    assert!(!f.config_home.join("hyprnux").exists());
    let initial = f.scheme();
    let opposite = if initial == 1 { "light" } else { "dark" };
    fs::create_dir_all(f.config_home.join("hyprnux")).unwrap();
    write_atomic(&f.appearance_file(), &theme(opposite));
    let signals = f.signals_after_change();
    assert_eq!(
        keys_of(&signals, "color-scheme"),
        vec![if initial == 1 { 2 } else { 1 }],
        "{signals:?}"
    );
}

/// A daemon whose bus goes away exits by itself, cleanly, instead
/// of sleeping on the appearance files forever.
#[test]
fn the_daemon_exits_when_its_bus_closes() {
    let mut f = Fixture::start("pb10", Some(&theme("dark")));
    f.bus.0.kill().unwrap();
    f.bus.0.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = f.daemon.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the daemon outlived its bus");
        thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "{status}");
}

/// Not an assertion of behaviour: prints the exported object for the record
/// (`cargo test -- --nocapture introspection`).
#[test]
fn introspection_lists_the_settings_interface() {
    let f = Fixture::start("pb7", Some(&theme("dark")));
    let xml: String = f
        .client
        .call_method(
            Some(BUS_NAME),
            PATH,
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    println!("{xml}");
    for needle in ["ReadAll", "Read", "SettingChanged", "version"] {
        assert!(xml.contains(needle), "missing {needle}");
    }
}
