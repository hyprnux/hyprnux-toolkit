//! `hyprnux-screencast-picker`: the program xdph runs to let the user choose
//! what to share, in place of its own `hyprland-share-picker`. xdph finds it
//! by name, through a link called `hyprland-share-picker` in a folder of its
//! own that comes first in its `PATH` (see `docs/screencast-relay.md`).
//!
//! xdph runs it once per request, waits for it, and reads one line of its
//! standard output: `[SELECTION]<flags>/<target>`, where the only flag that
//! means anything is `r` (return restore data) and the target is
//! `screen:<name>`, `window:<handle>`, `region:<screen>@<x>,<y>,<width>,<height>`
//! or `workspace-id:<id>`. No such line is a cancelled request. The program is
//! given `--allow-token` (or not) and environment variables listing the
//! screens (with their size), the windows and, when xdph has any to offer, the
//! workspaces.
//!
//! What this launcher does, in order:
//!
//! 1. connects to the shell's socket and checks, through the kernel, that it
//!    was made by the user's own `quickshell`;
//! 2. asks the ScreenCast relay which request this is (the app's name and
//!    icon, the source it chose last time), when the relay runs;
//! 3. hands the shell the request and the lists (the screens and the windows
//!    as xdph wrote them, the screens and the workspaces read), and waits for
//!    the person's choice (`flow.rs`);
//! 4. checks the choice against the lists, tells the relay what the person
//!    answered for "remember" (`Answer`), and only then prints the line.
//!
//! Sharing must always stay possible: whenever the shell cannot take part (no
//! socket, not the shell, no acknowledgement in time, busy, hung up), the
//! launcher runs xdph's own picker, `/usr/bin/hyprland-share-picker`, by its
//! absolute path, with the same arguments and the same environment. If that
//! program is not there either, it prints nothing and exits with an error.
//!
//! Standard output carries the selection line and nothing else; messages go
//! to standard error, and anything that names an app or a window only with
//! `HYPRNUX_SCREENCAST_DEBUG=1`.

#[path = "../exe_path.rs"]
mod exe_path;
mod flow;
mod lists;
mod log;
mod protocol;
mod relay_client;
mod shell;
mod target;

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use flow::{converse, Input, Outcome, Timeouts};
use relay_client::{Bus, Relay};

/// xdph's own picker, which runs when the shell cannot be used. Always this
/// absolute path, never one found through `PATH`: the link that sends xdph to
/// this launcher is in that `PATH`, and the original must not be found
/// through it.
const ORIGINAL_PICKER: &str = "/usr/bin/hyprland-share-picker";

/// Debug builds only, for the tests: the program to run in place of the
/// original picker. Release builds do not read it.
#[cfg(debug_assertions)]
const TEST_ORIGINAL_ENV: &str = "HYPRNUX_SCREENCAST_TEST_ORIGINAL_PICKER";

#[cfg(debug_assertions)]
fn original_picker() -> PathBuf {
    std::env::var_os(TEST_ORIGINAL_ENV)
        .filter(|path| !path.is_empty())
        .map_or_else(|| PathBuf::from(ORIGINAL_PICKER), PathBuf::from)
}

#[cfg(not(debug_assertions))]
fn original_picker() -> PathBuf {
    PathBuf::from(ORIGINAL_PICKER)
}

/// Runs xdph's own picker in place of this process, with the arguments and
/// the environment this one got. When it cannot, prints nothing: xdph reads
/// that as a cancelled request.
fn hand_over(why: &str) -> ExitCode {
    log::note(&format!("{why}: running the original picker"));
    let original = original_picker();
    let error = Command::new(&original)
        .args(std::env::args_os().skip(1))
        .exec();
    log::note(&format!(
        "cannot run {}: {error}; nothing is shared",
        original.display()
    ));
    ExitCode::FAILURE
}

/// The name of this request, for the shell to answer to. Unique enough: a
/// process id and a clock reading.
fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("{}-{nanos}", std::process::id())
}

/// One of the lists xdph gives its picker.
fn list(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|e| format!("{name} is not usable ({e})"))
}

/// A list that xdph may not give (an older one has no workspace list): absent,
/// empty or not text means an empty list, never a reason to hand over.
fn optional_list(name: &str) -> String {
    match std::env::var(name) {
        Ok(list) => list,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(e) => {
            log::note(&format!(
                "{name} is not usable ({e}): no workspace is offered"
            ));
            String::new()
        }
    }
}

fn print_selection(line: &str) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(line.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::note(&format!("cannot write the selection: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let allow_token = std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--allow-token");
    let timeouts = Timeouts::current();
    let (outputs, windows) = match (list(lists::OUTPUT_LIST_ENV), list(lists::WINDOW_LIST_ENV)) {
        (Ok(outputs), Ok(windows)) => (outputs, windows),
        (Err(why), _) | (_, Err(why)) => return hand_over(&why),
    };
    let workspaces = optional_list(lists::WORKSPACE_LIST_ENV);
    let Some(socket) = shell::socket_path() else {
        return hand_over("no runtime folder to find the shell's socket in");
    };
    let mut shell = match shell::connect(&socket, timeouts.write) {
        Ok(shell) => shell,
        Err(why) => return hand_over(&why),
    };
    let relay = match Bus::connect(timeouts.relay) {
        Ok(bus) => Some(bus),
        Err(why) => {
            log::note(&format!(
                "no relay ({why}): going on without the app and without remember"
            ));
            None
        }
    };
    let id = new_id();
    let outcome = converse(
        &mut shell,
        relay.as_ref().map(|bus| bus as &dyn Relay),
        &Input {
            id: &id,
            allow_token,
            outputs: &outputs,
            windows: &windows,
            workspaces: &workspaces,
        },
        &timeouts,
    );
    match outcome {
        Outcome::Selected(line) => print_selection(&line),
        Outcome::Nothing(code) => ExitCode::from(code),
        Outcome::Fallback(why) => hand_over(&why),
    }
}
