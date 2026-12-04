//! An app's tests never reach Hyprland: built as a dependency (here, an
//! integration test, a crate of its own where `cfg!(test)` is false for the
//! library, exactly like the tests of Réglages or the Store), `hyprctl`
//! stays refused until the program calls `hyprnux_ui::allow_compositor()`,
//! which only an app's `main()` does.
//!
//! The session is a fake one: `XDG_RUNTIME_DIR` and
//! `HYPRLAND_INSTANCE_SIGNATURE` point at a folder of this test, whose
//! `.socket.sock` this test serves itself. `hyprctl` is an absolute path
//! (`/usr/bin/hyprctl`), so a fake one on `PATH` would prove nothing: the
//! socket it would reach is what is faked instead. The live session is
//! never reached, whether the refusal holds or not.
//!
//! One test, both halves in order: the switch is per process and never
//! cleared, and the environment is set before anything reads it.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use hyprnux_appearance::testing::ScratchDir;
use hyprnux_ui::hyprland::hyprctl;

#[test]
fn hyprctl_is_refused_until_the_program_allows_it() {
    // Made first: `ScratchDir` reads the real `XDG_RUNTIME_DIR` once, for a
    // short base whatever the checkout's depth (a socket path fits 108 bytes).
    let scratch = ScratchDir::new("c391");
    let runtime = scratch.path().to_path_buf();
    std::fs::create_dir_all(runtime.join("hypr").join("s")).unwrap();
    // Before anything reads them: this process and every child it starts
    // only know the fake session.
    std::env::set_var("XDG_RUNTIME_DIR", &runtime);
    std::env::set_var("HYPRLAND_INSTANCE_SIGNATURE", "s");
    let socket = runtime.join("hypr").join("s").join(".socket.sock");
    // `sun_path` holds 108 bytes: a deep target folder must fail clearly.
    assert!(
        socket.as_os_str().len() < 108,
        "socket path too long: {}",
        socket.display()
    );
    let listener = UnixListener::bind(&socket).unwrap();

    // Not allowed: no session, no call, nothing reaches the socket.
    assert!(!hyprctl::compositor_allowed());
    assert_eq!(hyprctl::session_dir(), None);
    assert_eq!(hyprctl::request_socket(), None);
    let refused = hyprctl::run(["version"]).unwrap_err();
    assert!(refused.contains("allow_compositor"), "{refused}");
    listener.set_nonblocking(true).unwrap();
    match listener.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        other => panic!("the socket was reached before allow_compositor: {other:?}"),
    }
    listener.set_nonblocking(false).unwrap();

    // Allowed: the request reaches the (fake) session's socket.
    hyprnux_ui::allow_compositor();
    assert!(hyprctl::compositor_allowed());
    assert_eq!(hyprctl::session_dir(), Some(runtime.join("hypr").join("s")));
    if !Path::new(hyprctl::HYPRCTL).exists() {
        // A build machine without Hyprland: the refusal above is the proof.
        eprintln!("{} absent: the allowed half is not run", hyprctl::HYPRCTL);
        return;
    }
    let (sender, receiver) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 256];
        let read = stream.read(&mut request).unwrap();
        sender
            .send(String::from_utf8_lossy(&request[..read]).into_owned())
            .unwrap();
        stream.write_all(b"fake-reply").unwrap();
    });
    let output = hyprctl::run(["version"]).unwrap();
    let request = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    server.join().unwrap();
    assert!(request.contains("version"), "{request:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("fake-reply"));
}
