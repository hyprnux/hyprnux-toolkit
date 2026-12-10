//! What the launcher and the shell say to each other on the shell's socket
//! (`$XDG_RUNTIME_DIR/hyprnux-share-picker.sock`): one JSON object per line,
//! UTF-8, `"v": 1` in every message.
//!
//! - launcher to shell, once, the request:
//!   `{"v":1,"id":ID,"tokenDefault":BOOL,"relay":BOOL,"types":N,
//!   "app":{"name":S,"icon":S}|null,
//!   "remembered":{"kind":"screen"|"window","id":S,"windowClass":S}|null,
//!   "outputs":RAW,"windows":RAW}`. `outputs` and `windows` are xdph's lists
//!   exactly as it wrote them: the shell is the one place that parses them
//!   for display. `relay` says the person may be offered "remember" (the
//!   relay answered, and keeps a preference for this app). `types` is the
//!   mask of the portal's source types the app asked for, 0 when unknown.
//! - shell to launcher, in answer: `{"v":1,"id":ID,"shown":true}` within two
//!   seconds, then `{"v":1,"id":ID,"chosen":{"target":S,"remember":BOOL}}` or
//!   `{"v":1,"id":ID,"cancelled":true}`; or `{"v":1,"id":ID,"busy":true}`
//!   when it is showing another request.
//! - launcher to shell, when it gives up waiting: `{"v":1,"id":ID,"close":true}`.
//!
//! A line of the shell that is not valid JSON, has another version, or names
//! another id is not an answer to this request and is ignored.

use serde_json::{json, Value};

pub const VERSION: u64 = 1;

/// The app, as the relay names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub icon: String,
}

/// What the relay keeps for the app: the source the person chose last time
/// with "remember" on. `kind` is `"screen"` (`id` is the output's name) or
/// `"window"` (`window_class` is the window's class).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub kind: &'static str,
    pub id: String,
    pub window_class: String,
}

/// The request the launcher sends the shell.
pub struct Request<'a> {
    pub id: &'a str,
    pub token_default: bool,
    pub relay: bool,
    pub types: u32,
    pub app: Option<App>,
    pub remembered: Option<Remembered>,
    pub outputs: &'a str,
    pub windows: &'a str,
}

/// The request as one line, newline included.
pub fn request_line(request: &Request<'_>) -> String {
    let app = request
        .app
        .as_ref()
        .map(|app| json!({"name": app.name, "icon": app.icon}));
    let remembered = request
        .remembered
        .as_ref()
        .map(|r| json!({"kind": r.kind, "id": r.id, "windowClass": r.window_class}));
    let value = json!({
        "v": VERSION,
        "id": request.id,
        "tokenDefault": request.token_default,
        "relay": request.relay,
        "types": request.types,
        "app": app,
        "remembered": remembered,
        "outputs": request.outputs,
        "windows": request.windows,
    });
    format!("{value}\n")
}

/// The line that tells the shell to close its picker for this request.
pub fn close_line(id: &str) -> String {
    format!("{}\n", json!({"v": VERSION, "id": id, "close": true}))
}

/// What the shell says about a request.
#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    /// Its picker is on screen.
    Shown,
    /// It is showing another request and cannot take this one.
    Busy,
    /// The person closed the picker without choosing.
    Cancelled,
    /// The person chose `target` (as the shell wrote it, to be checked) and
    /// answered "remember" with `remember`.
    Chosen { target: String, remember: bool },
}

/// The message a line is, when it is one for request `id`.
pub fn parse_message(line: &str, id: &str) -> Option<Message> {
    let value: Value = serde_json::from_str(line).ok()?;
    let object = value.as_object()?;
    if object.get("v")?.as_u64()? != VERSION || object.get("id")?.as_str()? != id {
        return None;
    }
    let flag = |key: &str| object.get(key).and_then(Value::as_bool) == Some(true);
    if flag("busy") {
        return Some(Message::Busy);
    }
    if flag("cancelled") {
        return Some(Message::Cancelled);
    }
    if let Some(chosen) = object.get("chosen") {
        // A choice that does not read is still a choice, an unusable one: it
        // must not leave the launcher waiting for the person's real answer.
        let target = chosen
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let remember = chosen.get("remember").and_then(Value::as_bool) == Some(true);
        return Some(Message::Chosen { target, remember });
    }
    if flag("shown") {
        return Some(Message::Shown);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request<'static> {
        Request {
            id: "42-1",
            token_default: true,
            relay: true,
            types: 3,
            app: Some(App {
                name: "Recorder".to_string(),
                icon: "recorder-icon".to_string(),
            }),
            remembered: Some(Remembered {
                kind: "screen",
                id: "DP-2".to_string(),
                window_class: String::new(),
            }),
            outputs: "4:DP-2:0:0:2560:1440;",
            windows: "42[HC>]kitty[HT>]a \"quoted\"\ttitle\nwith a break[HE>]0[HA>]",
        }
    }

    #[test]
    fn the_request_is_one_line_of_json_with_every_field() {
        let line = request_line(&request());
        assert!(line.ends_with('\n'));
        assert_eq!(
            line.matches('\n').count(),
            1,
            "one line, whatever the lists hold"
        );
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            value,
            json!({
                "v": 1,
                "id": "42-1",
                "tokenDefault": true,
                "relay": true,
                "types": 3,
                "app": {"name": "Recorder", "icon": "recorder-icon"},
                "remembered": {"kind": "screen", "id": "DP-2", "windowClass": ""},
                "outputs": "4:DP-2:0:0:2560:1440;",
                "windows": "42[HC>]kitty[HT>]a \"quoted\"\ttitle\nwith a break[HE>]0[HA>]",
            })
        );
    }

    #[test]
    fn without_the_relay_there_is_no_app_and_no_preference() {
        let mut bare = request();
        bare.relay = false;
        bare.types = 0;
        bare.app = None;
        bare.remembered = None;
        let value: Value = serde_json::from_str(&request_line(&bare)).unwrap();
        assert_eq!(value["relay"], json!(false));
        assert_eq!(value["types"], json!(0));
        assert_eq!(value["app"], Value::Null);
        assert_eq!(value["remembered"], Value::Null);
        // A window preference carries the class.
        let mut window = request();
        window.remembered = Some(Remembered {
            kind: "window",
            id: String::new(),
            window_class: "firefox".to_string(),
        });
        let value: Value = serde_json::from_str(&request_line(&window)).unwrap();
        assert_eq!(
            value["remembered"],
            json!({"kind": "window", "id": "", "windowClass": "firefox"})
        );
    }

    #[test]
    fn the_close_line_names_the_request() {
        let value: Value = serde_json::from_str(&close_line("42-1")).unwrap();
        assert_eq!(value, json!({"v": 1, "id": "42-1", "close": true}));
        assert!(close_line("42-1").ends_with('\n'));
    }

    #[test]
    fn the_shells_messages_are_read() {
        let read = |line: &str| parse_message(line, "42-1");
        assert_eq!(
            read(r#"{"v":1,"id":"42-1","shown":true}"#),
            Some(Message::Shown)
        );
        assert_eq!(
            read(r#"{"v":1,"id":"42-1","busy":true}"#),
            Some(Message::Busy)
        );
        assert_eq!(
            read(r#"{"v":1,"id":"42-1","cancelled":true}"#),
            Some(Message::Cancelled)
        );
        assert_eq!(
            read(r#"{"v":1,"id":"42-1","chosen":{"target":"screen:DP-2","remember":true}}"#),
            Some(Message::Chosen {
                target: "screen:DP-2".to_string(),
                remember: true
            })
        );
        // "remember" is false unless it is the boolean true.
        for chosen in [
            r#"{"target":"window:42"}"#,
            r#"{"target":"window:42","remember":false}"#,
            r#"{"target":"window:42","remember":"yes"}"#,
            r#"{"target":"window:42","remember":1}"#,
        ] {
            let line = format!(r#"{{"v":1,"id":"42-1","chosen":{chosen}}}"#);
            assert_eq!(
                read(&line),
                Some(Message::Chosen {
                    target: "window:42".to_string(),
                    remember: false
                }),
                "{chosen}"
            );
        }
        // Extra keys are ignored.
        assert_eq!(
            read(r#"{"v":1,"id":"42-1","shown":true,"extra":[1,2]}"#),
            Some(Message::Shown)
        );
    }

    #[test]
    fn a_choice_that_does_not_read_is_an_unusable_choice_not_silence() {
        for chosen in [
            "true",
            "null",
            "{}",
            r#"{"target":7}"#,
            r#"{"target":null}"#,
        ] {
            let line = format!(r#"{{"v":1,"id":"42-1","chosen":{chosen}}}"#);
            assert_eq!(
                parse_message(&line, "42-1"),
                Some(Message::Chosen {
                    target: String::new(),
                    remember: false
                }),
                "{chosen}"
            );
        }
    }

    #[test]
    fn anything_that_is_not_for_this_request_is_ignored() {
        for line in [
            "",
            "not json",
            "[]",
            "null",
            r#"{"v":1,"shown":true}"#,
            r#"{"v":2,"id":"42-1","shown":true}"#,
            r#"{"v":"1","id":"42-1","shown":true}"#,
            r#"{"id":"42-1","shown":true}"#,
            r#"{"v":1,"id":"other","shown":true}"#,
            r#"{"v":1,"id":42,"shown":true}"#,
            r#"{"v":1,"id":"42-1"}"#,
            r#"{"v":1,"id":"42-1","shown":false}"#,
            r#"{"v":1,"id":"42-1","shown":"true"}"#,
            r#"{"v":1,"id":"42-1","busy":false}"#,
            r#"{"v":1,"id":"42-1","cancelled":1}"#,
        ] {
            assert_eq!(parse_message(line, "42-1"), None, "{line:?}");
        }
    }

    #[test]
    fn a_final_answer_wins_over_the_acknowledgement() {
        assert_eq!(
            parse_message(r#"{"v":1,"id":"1-1","shown":true,"cancelled":true}"#, "1-1"),
            Some(Message::Cancelled)
        );
        assert_eq!(
            parse_message(r#"{"v":1,"id":"1-1","shown":true,"busy":true}"#, "1-1"),
            Some(Message::Busy)
        );
    }
}
