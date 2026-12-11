//! The conversation of the launcher with the shell, from the request to the
//! line xdph reads. Sharing must always stay possible, so every way the shell
//! can fail to take part ends in [`Outcome::Fallback`]: the original picker
//! runs instead.
//!
//! 1. The request goes out (see `protocol.rs`), with what the relay says about
//!    the app when it says anything.
//! 2. The shell has [`Timeouts::ack`] to say `shown`. `busy`, a closed
//!    socket, or silence: fallback.
//! 3. The person has [`Timeouts::choice`] from then on. Past it the launcher
//!    tells the shell to close, prints nothing and gives up, which xdph reads
//!    as a cancelled request.
//! 4. A choice is checked against the lists xdph gave (`target.rs`). The relay
//!    is told what the person answered for "remember" (`Answer`) BEFORE the line
//!    is printed, and the `r` flag, which makes xdph return restore data to the
//!    relay, goes out only if the relay took the answer.
//!
//! A cancelled request, a target that is not on the lists and a choice that
//! reaches the launcher after the person closed the picker all print nothing.

use std::time::{Duration, Instant};

use crate::lists::Lists;
use crate::log;
use crate::protocol::{close_line, parse_message, request_line, Message, Request};
use crate::relay_client::{the_one_waiting, Info, Relay};
use crate::shell::{Line, Shell};
use crate::target::{selection_line, validate};

/// How long each step may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    /// A call to the relay.
    pub relay: Duration,
    /// From the request to the shell's `shown`.
    pub ack: Duration,
    /// From `shown` to the person's choice.
    pub choice: Duration,
    /// Connecting to the shell, and handing it a line.
    pub write: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            relay: Duration::from_secs(2),
            ack: Duration::from_secs(2),
            choice: Duration::from_secs(5 * 60),
            write: Duration::from_secs(2),
        }
    }
}

/// Debug builds only, for the tests: `relay,ack,choice` in milliseconds, an
/// empty item keeping its default. Release builds never read it.
#[cfg(debug_assertions)]
pub const TEST_TIMEOUTS_ENV: &str = "HYPRNUX_SCREENCAST_TEST_TIMEOUTS_MS";

#[cfg(any(debug_assertions, test))]
fn with_overrides(raw: &str, base: Timeouts) -> Timeouts {
    let mut parts = raw
        .split(',')
        .map(|part| part.trim().parse::<u64>().ok().map(Duration::from_millis));
    Timeouts {
        relay: parts.next().flatten().unwrap_or(base.relay),
        ack: parts.next().flatten().unwrap_or(base.ack),
        choice: parts.next().flatten().unwrap_or(base.choice),
        write: base.write,
    }
}

impl Timeouts {
    /// The durations in force: the defaults, or in a debug build what the
    /// tests set.
    pub fn current() -> Self {
        #[cfg(debug_assertions)]
        if let Some(raw) = std::env::var_os(TEST_TIMEOUTS_ENV) {
            return with_overrides(&raw.to_string_lossy(), Self::default());
        }
        Self::default()
    }
}

/// What xdph handed the launcher, and the id of this request.
pub struct Input<'a> {
    pub id: &'a str,
    /// The launcher was started with `--allow-token`.
    pub allow_token: bool,
    pub outputs: &'a str,
    pub windows: &'a str,
    /// `XDPH_WORKSPACE_SHARING_LIST_V3`, empty when xdph did not send it.
    pub workspaces: &'a str,
}

/// How the conversation ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The line to print (newline included).
    Selected(String),
    /// Print nothing: xdph reads that as a cancelled request. The exit code
    /// (xdph does not look at it) is 0 for the person's own cancellation and
    /// 1 for anything else.
    Nothing(u8),
    /// The shell cannot be used; why. The original picker takes over.
    Fallback(String),
}

fn fallback(why: &str) -> Outcome {
    Outcome::Fallback(why.to_string())
}

/// What the relay says about this request, or `None` (and why, in the log).
fn ask_relay(relay: Option<&dyn Relay>) -> Option<Info> {
    let relay = relay?;
    match relay.pending() {
        Ok(rows) => {
            let info = the_one_waiting(rows);
            if info.is_none() {
                log::note("the relay shows no request waiting for a choice");
            }
            info
        }
        Err(why) => {
            log::note(&format!(
                "no word from the relay ({why}): going on without the app and without remember"
            ));
            None
        }
    }
}

/// Tells the shell to close its picker for this request, if it still can.
fn close(shell: &mut Shell, id: &str, timeouts: &Timeouts) {
    let _ = shell.send(&close_line(id), timeouts.write);
}

/// What a choice becomes: the line to print, once the relay has been told.
fn finish(
    target: &str,
    remember: bool,
    lists: &Lists,
    info: Option<&Info>,
    relay: Option<&dyn Relay>,
) -> Outcome {
    // Without a word from the relay the launcher does not know what was
    // asked: 0, which allows every kind, as xdph's own picker does. A relay's
    // answer is never 0 (see `asked_types`).
    let types = info.map_or(0, |info| info.types);
    let Some(target) = validate(target, lists, types) else {
        log::note("the shell chose something that is not on the lists: nothing is shared");
        return Outcome::Nothing(1);
    };
    log::debug_note(|| format!("chosen: {}", target.text()));
    let mut flag_r = false;
    if let (Some(info), Some(relay)) = (info, relay) {
        // The relay decides what is kept, and only for an app it may keep
        // anything for.
        match relay.answer(&info.request, remember && info.remember_allowed) {
            Ok(()) => flag_r = true,
            Err(why) => log::note(&format!(
                "the relay did not take the answer ({why}): going on without remember"
            )),
        }
    }
    Outcome::Selected(selection_line(&target, flag_r))
}

/// Runs the conversation on a shell that has been checked.
pub fn converse(
    shell: &mut Shell,
    relay: Option<&dyn Relay>,
    input: &Input<'_>,
    timeouts: &Timeouts,
) -> Outcome {
    let id = input.id;
    let lists = Lists::parse(input.outputs, input.windows, input.workspaces);
    let info = ask_relay(relay);
    if let Some(info) = &info {
        log::debug_note(|| format!("for the app \"{}\"", info.app.name));
    }
    let line = request_line(&Request {
        id,
        token_default: input.allow_token,
        relay: info.as_ref().is_some_and(|info| info.remember_allowed),
        // What the shell is sent is what the launcher checks the answer
        // against: the relay's mask with a 0 read as monitors, or 0 when no
        // relay said what was asked.
        types: info.as_ref().map_or(0, |info| info.types),
        app: info.as_ref().map(|info| info.app.clone()),
        remembered: info.as_ref().and_then(|info| info.remembered.clone()),
        outputs: input.outputs,
        windows: input.windows,
        screens: &lists.screens,
        workspaces: &lists.workspaces,
    });
    if let Err(e) = shell.send(&line, timeouts.write) {
        return Outcome::Fallback(format!("cannot talk to the shell: {e}"));
    }

    // The shell has to say it is showing the request.
    let ack_by = Instant::now() + timeouts.ack;
    loop {
        match shell.next_line(ack_by) {
            Line::Text(text) => match parse_message(&text, id) {
                Some(Message::Shown) => break,
                Some(Message::Busy) => return fallback("the shell is showing another request"),
                Some(Message::Cancelled) => return Outcome::Nothing(0),
                Some(Message::Chosen { target, remember }) => {
                    return finish(&target, remember, &lists, info.as_ref(), relay)
                }
                None => {}
            },
            Line::Closed => return fallback("the shell closed the socket before it answered"),
            Line::TimedOut => {
                close(shell, id, timeouts);
                return fallback("the shell did not say it shows the request in time");
            }
        }
    }

    // The person chooses, or does not.
    let choose_by = Instant::now() + timeouts.choice;
    loop {
        match shell.next_line(choose_by) {
            Line::Text(text) => match parse_message(&text, id) {
                Some(Message::Cancelled) => return Outcome::Nothing(0),
                Some(Message::Chosen { target, remember }) => {
                    return finish(&target, remember, &lists, info.as_ref(), relay)
                }
                Some(Message::Busy) => {
                    close(shell, id, timeouts);
                    return fallback("the shell said it is busy after it showed the request");
                }
                Some(Message::Shown) | None => {}
            },
            Line::Closed => return fallback("the shell closed the socket before the answer"),
            Line::TimedOut => {
                close(shell, id, timeouts);
                log::note("no choice in time: closing the picker, nothing is shared");
                return Outcome::Nothing(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay_client::Row;
    use serde_json::{json, Value};
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::thread::{self, JoinHandle};

    const ID: &str = "7-1";
    const OUTPUTS: &str = "4:DP-2:0:0:2560:1440;8:HDMI-A-1:2560:0:1920:1080;";
    const WINDOWS: &str = "42[HC>]kitty[HT>]~/src[HE>]0[HA>]";
    const WORKSPACES: &str = "5[HN>]3:web[HM>]1:4:DP-2[HE>]";

    fn quick() -> Timeouts {
        Timeouts {
            relay: Duration::from_millis(200),
            ack: Duration::from_millis(800),
            choice: Duration::from_millis(800),
            write: Duration::from_secs(2),
        }
    }

    /// The shell's end of the connection.
    struct Remote {
        reader: BufReader<UnixStream>,
        stream: UnixStream,
    }

    impl Remote {
        fn line(&mut self) -> Option<Value> {
            self.stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut text = String::new();
            match self.reader.read_line(&mut text) {
                Ok(0) | Err(_) => None,
                Ok(_) => serde_json::from_str(&text).ok(),
            }
        }

        fn say(&mut self, value: Value) {
            let _ = writeln!(self.stream, "{value}");
        }

        fn shown(&mut self) {
            self.say(json!({"v": 1, "id": ID, "shown": true}));
        }

        fn chose(&mut self, target: &str, remember: bool) {
            self.say(json!({"v": 1, "id": ID, "chosen": {"target": target, "remember": remember}}));
        }
    }

    /// A shell running `script`, which gets the request first; and the
    /// launcher's end.
    fn shell_running<T: Send + 'static>(
        script: impl FnOnce(&mut Remote, Value) -> T + Send + 'static,
    ) -> (Shell, JoinHandle<T>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let handle = thread::spawn(move || {
            let mut remote = Remote {
                reader: BufReader::new(theirs.try_clone().unwrap()),
                stream: theirs,
            };
            let request = remote.line().expect("a request");
            script(&mut remote, request)
        });
        (Shell::new(ours), handle)
    }

    struct FakeRelay {
        rows: Result<Vec<Row>, String>,
        answer: Result<(), String>,
        answers: RefCell<Vec<(String, bool)>>,
    }

    impl FakeRelay {
        fn with(rows: Vec<Row>) -> Self {
            Self {
                rows: Ok(rows),
                answer: Ok(()),
                answers: RefCell::new(Vec::new()),
            }
        }

        fn answers(&self) -> Vec<(String, bool)> {
            self.answers.borrow().clone()
        }
    }

    impl Relay for FakeRelay {
        fn pending(&self) -> Result<Vec<Row>, String> {
            self.rows.clone()
        }

        fn answer(&self, request: &str, remember: bool) -> Result<(), String> {
            self.answers
                .borrow_mut()
                .push((request.to_string(), remember));
            self.answer.clone()
        }
    }

    fn row(request: &str, types: u32, remember_allowed: bool) -> Row {
        (
            "org.example.Recorder".to_string(),
            "Recorder".to_string(),
            "recorder-icon".to_string(),
            remember_allowed,
            1,
            "HDMI-A-1".to_string(),
            String::new(),
            String::new(),
            0,
            request.to_string(),
            types,
            0,
        )
    }

    fn run(shell: &mut Shell, relay: Option<&dyn Relay>) -> Outcome {
        run_with(shell, relay, &quick(), false)
    }

    fn run_with(
        shell: &mut Shell,
        relay: Option<&dyn Relay>,
        timeouts: &Timeouts,
        allow_token: bool,
    ) -> Outcome {
        converse(
            shell,
            relay,
            &Input {
                id: ID,
                allow_token,
                outputs: OUTPUTS,
                windows: WINDOWS,
                workspaces: WORKSPACES,
            },
            timeouts,
        )
    }

    #[test]
    fn a_screen_is_chosen_and_the_relay_is_told_before_the_line_goes_out() {
        let relay = FakeRelay::with(vec![row("r5", 1, true)]);
        let (mut shell, remote) = shell_running(|remote, request| {
            remote.shown();
            remote.chose("screen:DP-2", true);
            request
        });
        let outcome = run_with(&mut shell, Some(&relay), &quick(), true);
        assert_eq!(
            outcome,
            Outcome::Selected("[SELECTION]r/screen:DP-2\n".to_string())
        );
        assert_eq!(relay.answers(), vec![("r5".to_string(), true)]);
        // What the shell was asked.
        let request = remote.join().unwrap();
        assert_eq!(
            request,
            json!({
                "v": 1,
                "id": ID,
                "tokenDefault": true,
                "relay": true,
                "types": 1,
                "app": {"name": "Recorder", "icon": "recorder-icon"},
                "remembered": {"kind": "screen", "id": "HDMI-A-1", "windowClass": ""},
                "outputs": OUTPUTS,
                "windows": WINDOWS,
                "screens": [
                    {"name": "DP-2", "x": 0, "y": 0, "width": 2560, "height": 1440},
                    {"name": "HDMI-A-1", "x": 2560, "y": 0, "width": 1920, "height": 1080},
                ],
                "workspaces": [{"id": 5, "name": "web", "outputs": ["DP-2"]}],
            })
        );
    }

    #[test]
    fn a_region_is_chosen_checked_against_its_screen_and_printed_in_xdphs_form() {
        let relay = FakeRelay::with(vec![row("r5", 1, true)]);
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.chose("region:HDMI-A-1@100,50,640,480", true);
        });
        assert_eq!(
            run(&mut shell, Some(&relay)),
            Outcome::Selected("[SELECTION]r/region:HDMI-A-1@100,50,640,480\n".to_string())
        );
        // The relay was told before the line went out.
        assert_eq!(relay.answers(), vec![("r5".to_string(), true)]);
        remote.join().unwrap();
    }

    #[test]
    fn a_workspace_is_chosen_by_the_id_of_this_request_and_printed_in_xdphs_form() {
        for (types, chosen) in [
            (1, "workspace:5"),
            (4, "workspace:5"),
            (0, "workspace-id:5"),
        ] {
            let relay = FakeRelay::with(vec![row("r5", types, true)]);
            let (mut shell, remote) = shell_running(move |remote, _| {
                remote.shown();
                remote.chose(chosen, false);
            });
            assert_eq!(
                run(&mut shell, Some(&relay)),
                Outcome::Selected("[SELECTION]r/workspace-id:5\n".to_string()),
                "{chosen}"
            );
            assert_eq!(relay.answers(), vec![("r5".to_string(), false)]);
            remote.join().unwrap();
        }
    }

    #[test]
    fn a_region_or_a_workspace_for_an_app_that_asked_for_windows_only_prints_nothing() {
        for chosen in ["region:DP-2@0,0,10,10", "workspace:5"] {
            let relay = FakeRelay::with(vec![row("r5", 2, true)]);
            let (mut shell, remote) = shell_running(move |remote, _| {
                remote.shown();
                remote.chose(chosen, true);
                remote.line()
            });
            assert_eq!(run(&mut shell, Some(&relay)), Outcome::Nothing(1));
            assert!(relay.answers().is_empty());
            drop(shell);
            assert_eq!(remote.join().unwrap(), None);
        }
    }

    #[test]
    fn without_a_workspace_list_there_is_no_workspace_to_choose() {
        let (mut shell, remote) = shell_running(|remote, request| {
            remote.shown();
            remote.chose("workspace:5", false);
            request
        });
        let outcome = converse(
            &mut shell,
            None,
            &Input {
                id: ID,
                allow_token: false,
                outputs: OUTPUTS,
                windows: WINDOWS,
                workspaces: "",
            },
            &quick(),
        );
        assert_eq!(outcome, Outcome::Nothing(1));
        assert_eq!(remote.join().unwrap()["workspaces"], json!([]));
    }

    #[test]
    fn a_window_without_remember_still_carries_the_flag_once_the_relay_took_the_answer() {
        let relay = FakeRelay::with(vec![row("r5", 3, true)]);
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.chose("window:42", false);
        });
        assert_eq!(
            run(&mut shell, Some(&relay)),
            Outcome::Selected("[SELECTION]r/window:42\n".to_string())
        );
        assert_eq!(relay.answers(), vec![("r5".to_string(), false)]);
        remote.join().unwrap();
    }

    #[test]
    fn remember_is_never_passed_on_for_an_app_the_relay_keeps_nothing_for() {
        let relay = FakeRelay::with(vec![row("r5", 3, false)]);
        let (mut shell, remote) = shell_running(|remote, request| {
            remote.shown();
            // Even a shell that says yes.
            remote.chose("screen:DP-2", true);
            request
        });
        assert_eq!(
            run(&mut shell, Some(&relay)),
            Outcome::Selected("[SELECTION]r/screen:DP-2\n".to_string())
        );
        assert_eq!(relay.answers(), vec![("r5".to_string(), false)]);
        assert_eq!(remote.join().unwrap()["relay"], json!(false));
    }

    #[test]
    fn without_the_relay_there_is_no_remember_and_no_flag() {
        let (mut shell, remote) = shell_running(|remote, request| {
            remote.shown();
            remote.chose("screen:HDMI-A-1", true);
            request
        });
        assert_eq!(
            run(&mut shell, None),
            Outcome::Selected("[SELECTION]/screen:HDMI-A-1\n".to_string())
        );
        let request = remote.join().unwrap();
        assert_eq!(request["relay"], json!(false));
        assert_eq!(request["app"], Value::Null);
        assert_eq!(request["remembered"], Value::Null);
        assert_eq!(request["types"], json!(0));
        assert_eq!(request["tokenDefault"], json!(false));
    }

    #[test]
    fn a_relay_that_has_no_request_waiting_or_fails_is_the_same_as_none() {
        let started = {
            let mut row = row("r5", 1, true);
            row.11 = 1;
            row
        };
        let relays = [
            FakeRelay::with(Vec::new()),
            FakeRelay::with(vec![started]),
            FakeRelay {
                rows: Err("AccessDenied".to_string()),
                ..FakeRelay::with(Vec::new())
            },
        ];
        for relay in relays {
            let (mut shell, remote) = shell_running(|remote, request| {
                remote.shown();
                remote.chose("screen:DP-2", true);
                request
            });
            assert_eq!(
                run(&mut shell, Some(&relay)),
                Outcome::Selected("[SELECTION]/screen:DP-2\n".to_string())
            );
            assert!(relay.answers().is_empty());
            // No row for this request: nothing is known of what was asked.
            let request = remote.join().unwrap();
            assert_eq!(request["app"], Value::Null);
            assert_eq!(request["types"], json!(0));
        }
    }

    #[test]
    fn what_the_relay_says_the_app_asked_decides_what_may_be_chosen_and_is_sent_to_the_shell() {
        let kinds = [
            ("screen:DP-2", "[SELECTION]r/screen:DP-2\n"),
            ("window:42", "[SELECTION]r/window:42\n"),
            (
                "region:DP-2@0,0,10,10",
                "[SELECTION]r/region:DP-2@0,0,10,10\n",
            ),
            ("workspace:5", "[SELECTION]r/workspace-id:5\n"),
        ];
        // The mask in the relay's row, the mask the shell is sent, and
        // whether a screen, a window, a region and a workspace may be chosen.
        // A 0 is a question with no usable mask: it reads as monitors.
        for (in_the_row, sent, allowed) in [
            (0u32, 1u32, [true, false, true, true]),
            (1, 1, [true, false, true, true]),
            (2, 2, [false, true, false, false]),
            (3, 3, [true, true, true, true]),
            (4, 4, [false, false, true, true]),
        ] {
            for ((chosen, line), allowed) in kinds.into_iter().zip(allowed) {
                let what = format!("row {in_the_row}, {chosen}");
                let relay = FakeRelay::with(vec![row("r5", in_the_row, true)]);
                let (mut shell, remote) = shell_running(move |remote, request| {
                    remote.shown();
                    remote.chose(chosen, false);
                    request
                });
                let outcome = run(&mut shell, Some(&relay));
                if allowed {
                    assert_eq!(outcome, Outcome::Selected(line.to_string()), "{what}");
                    assert_eq!(relay.answers(), vec![("r5".to_string(), false)], "{what}");
                } else {
                    assert_eq!(outcome, Outcome::Nothing(1), "{what}");
                    assert!(relay.answers().is_empty(), "{what}");
                }
                assert_eq!(remote.join().unwrap()["types"], json!(sent), "{what}");
            }
        }
    }

    #[test]
    fn a_zero_from_a_relay_that_keeps_nothing_for_the_app_is_sent_as_monitors_too() {
        let relay = FakeRelay::with(vec![row("r5", 0, false)]);
        let (mut shell, remote) = shell_running(|remote, request| {
            remote.shown();
            remote.chose("window:42", false);
            request
        });
        // A window is not what an app that asked for the default may be given.
        assert_eq!(run(&mut shell, Some(&relay)), Outcome::Nothing(1));
        let request = remote.join().unwrap();
        assert_eq!(request["types"], json!(1));
        assert_eq!(request["relay"], json!(false));
    }

    #[test]
    fn without_the_relay_every_kind_may_be_chosen_and_the_shell_is_sent_a_zero() {
        for (chosen, line) in [
            ("screen:DP-2", "[SELECTION]/screen:DP-2\n"),
            ("window:42", "[SELECTION]/window:42\n"),
            (
                "region:DP-2@0,0,10,10",
                "[SELECTION]/region:DP-2@0,0,10,10\n",
            ),
            ("workspace:5", "[SELECTION]/workspace-id:5\n"),
        ] {
            let (mut shell, remote) = shell_running(move |remote, request| {
                remote.shown();
                remote.chose(chosen, false);
                request
            });
            assert_eq!(
                run(&mut shell, None),
                Outcome::Selected(line.to_string()),
                "{chosen}"
            );
            let request = remote.join().unwrap();
            assert_eq!(request["types"], json!(0), "{chosen}");
            assert_eq!(request["relay"], json!(false), "{chosen}");
        }
    }

    #[test]
    fn a_relay_that_refuses_the_answer_gets_no_flag() {
        let relay = FakeRelay {
            answer: Err("Failed: already answered".to_string()),
            ..FakeRelay::with(vec![row("r5", 3, true)])
        };
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.chose("screen:DP-2", true);
        });
        assert_eq!(
            run(&mut shell, Some(&relay)),
            Outcome::Selected("[SELECTION]/screen:DP-2\n".to_string())
        );
        // It was asked, once.
        assert_eq!(relay.answers(), vec![("r5".to_string(), true)]);
        remote.join().unwrap();
    }

    #[test]
    fn a_target_off_the_lists_or_of_a_kind_not_asked_for_prints_nothing_and_asks_nothing() {
        for (types, target) in [
            (3, "screen:HDMI-9"),
            (3, "window:43"),
            (3, "window:0x2a"),
            (3, "screen:DP-2\n[SELECTION]r/screen:DP-2"),
            (3, "workspace:1"),
            (3, "workspace:0"),
            (3, "workspace:web"),
            (3, "workspace:05"),
            (7, "region:DP-2@0,0,2561,10"),
            (7, "region:HDMI-A-1@0,0,1921,1"),
            (7, "region:DP-9@0,0,10,10"),
            (7, "region:DP-2@0,0,0,10"),
            (7, "region:DP-2@0,0,10,10\n[SELECTION]r/screen:DP-2"),
            (3, ""),
            // A window for an app that asked for a monitor only.
            (1, "window:42"),
            (2, "screen:DP-2"),
        ] {
            let relay = FakeRelay::with(vec![row("r5", types, true)]);
            let target = target.to_string();
            let (mut shell, remote) = shell_running(move |remote, _| {
                remote.shown();
                remote.chose(&target, true);
                // Nothing more is said to a shell that chose badly.
                remote.line()
            });
            assert_eq!(
                run(&mut shell, Some(&relay)),
                Outcome::Nothing(1),
                "{types}"
            );
            assert!(relay.answers().is_empty());
            drop(shell);
            assert_eq!(remote.join().unwrap(), None);
        }
    }

    #[test]
    fn a_choice_that_does_not_read_prints_nothing() {
        let relay = FakeRelay::with(vec![row("r5", 3, true)]);
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.say(json!({"v": 1, "id": ID, "chosen": {"remember": true}}));
        });
        assert_eq!(run(&mut shell, Some(&relay)), Outcome::Nothing(1));
        assert!(relay.answers().is_empty());
        remote.join().unwrap();
    }

    #[test]
    fn a_cancelled_request_prints_nothing_and_exits_cleanly() {
        let relay = FakeRelay::with(vec![row("r5", 3, true)]);
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.say(json!({"v": 1, "id": ID, "cancelled": true}));
        });
        assert_eq!(run(&mut shell, Some(&relay)), Outcome::Nothing(0));
        assert!(relay.answers().is_empty());
        remote.join().unwrap();
    }

    #[test]
    fn an_answer_before_the_acknowledgement_counts() {
        let (mut shell, remote) = shell_running(|remote, _| remote.chose("window:42", false));
        assert_eq!(
            run(&mut shell, None),
            Outcome::Selected("[SELECTION]/window:42\n".to_string())
        );
        remote.join().unwrap();
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.say(json!({"v": 1, "id": ID, "cancelled": true}));
        });
        assert_eq!(run(&mut shell, None), Outcome::Nothing(0));
        remote.join().unwrap();
    }

    #[test]
    fn what_is_not_for_this_request_is_ignored() {
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.say(json!({"v": 1, "id": "other", "chosen": {"target": "screen:DP-2"}}));
            remote.say(json!({"v": 2, "id": ID, "cancelled": true}));
            remote.stream.write_all(b"not json at all\n").unwrap();
            remote.shown();
            remote.say(json!({"v": 1, "id": "other", "cancelled": true}));
            remote.say(json!({"v": 1, "id": ID, "shown": true}));
            remote.chose("window:42", false);
        });
        assert_eq!(
            run(&mut shell, None),
            Outcome::Selected("[SELECTION]/window:42\n".to_string())
        );
        remote.join().unwrap();
    }

    #[test]
    fn a_busy_shell_gets_the_original_picker() {
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.say(json!({"v": 1, "id": ID, "busy": true}));
        });
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
        remote.join().unwrap();
    }

    #[test]
    fn a_shell_that_says_nothing_gets_the_original_picker_and_is_told_to_close() {
        let (mut shell, remote) = shell_running(|remote, _| remote.line());
        let started = Instant::now();
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            remote.join().unwrap(),
            Some(json!({"v": 1, "id": ID, "close": true}))
        );
    }

    #[test]
    fn a_shell_that_hangs_up_gets_the_original_picker() {
        // Before it says anything.
        let (mut shell, remote) = shell_running(|_, _| {});
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
        remote.join().unwrap();
        // After it said it is showing the request.
        let (mut shell, remote) = shell_running(|remote, _| remote.shown());
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
        remote.join().unwrap();
        // A shell that is gone before the request is written.
        let (ours, theirs) = UnixStream::pair().unwrap();
        drop(theirs);
        let mut shell = Shell::new(ours);
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
    }

    #[test]
    fn a_shell_that_turns_busy_after_showing_gets_the_original_picker() {
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.say(json!({"v": 1, "id": ID, "busy": true}));
            remote.line()
        });
        assert!(matches!(run(&mut shell, None), Outcome::Fallback(_)));
        assert_eq!(
            remote.join().unwrap(),
            Some(json!({"v": 1, "id": ID, "close": true}))
        );
    }

    #[test]
    fn without_a_choice_in_time_the_shell_is_told_to_close_and_nothing_is_printed() {
        let relay = FakeRelay::with(vec![row("r5", 3, true)]);
        let (mut shell, remote) = shell_running(|remote, _| {
            remote.shown();
            remote.line()
        });
        let started = Instant::now();
        assert_eq!(run(&mut shell, Some(&relay)), Outcome::Nothing(1));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(relay.answers().is_empty());
        assert_eq!(
            remote.join().unwrap(),
            Some(json!({"v": 1, "id": ID, "close": true}))
        );
    }

    #[test]
    fn the_choice_clock_starts_at_the_acknowledgement() {
        // The shell takes most of the acknowledgement time, then the person
        // takes most of the choice time: neither alone is over.
        let timeouts = Timeouts {
            ack: Duration::from_millis(1500),
            choice: Duration::from_millis(1500),
            ..quick()
        };
        let (mut shell, remote) = shell_running(|remote, _| {
            thread::sleep(Duration::from_millis(800));
            remote.shown();
            thread::sleep(Duration::from_millis(800));
            remote.chose("screen:DP-2", false);
        });
        assert_eq!(
            run_with(&mut shell, None, &timeouts, false),
            Outcome::Selected("[SELECTION]/screen:DP-2\n".to_string())
        );
        remote.join().unwrap();
    }

    #[test]
    fn the_test_timeouts_override_the_defaults_item_by_item() {
        let base = Timeouts::default();
        let ms = Duration::from_millis;
        assert_eq!(
            with_overrides("100,200,300", base),
            Timeouts {
                relay: ms(100),
                ack: ms(200),
                choice: ms(300),
                write: base.write
            }
        );
        let partial = with_overrides(",50", base);
        assert_eq!(
            (partial.relay, partial.ack, partial.choice),
            (base.relay, ms(50), base.choice)
        );
        assert_eq!(with_overrides("", base), base);
        assert_eq!(with_overrides("x,-1,1.5", base), base);
        assert_eq!(base.choice, Duration::from_secs(300));
        assert_eq!(base.ack, Duration::from_secs(2));
    }
}
