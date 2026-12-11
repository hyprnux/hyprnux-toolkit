//! What the launcher and the shell say to each other on the shell's socket
//! (`$XDG_RUNTIME_DIR/hyprnux-share-picker.sock`): one JSON object per line,
//! UTF-8, `"v": 1` in every message.
//!
//! - launcher to shell, once, the request:
//!   `{"v":1,"id":ID,"tokenDefault":BOOL,"relay":BOOL,"types":N,
//!   "app":{"name":S,"icon":S}|null,
//!   "remembered":REMEMBERED|null,
//!   "outputs":RAW,"windows":RAW,
//!   "screens":[{"name":S,"x":N,"y":N,"width":N,"height":N},..],
//!   "workspaces":[{"id":N,"name":S,"outputs":[S,..]},..]}`.
//!   `outputs` and `windows` are xdph's lists exactly as it wrote them, for
//!   the shell to parse for display. `screens` and `workspaces` are the same
//!   screens and the workspaces the launcher parsed, which are the ones it
//!   checks the answer against: a screen carries its logical rectangle (`x` and
//!   `y` may be negative; all four are left out for a screen whose geometry did
//!   not read, which takes no region), a workspace its id (good for this
//!   request only; the name is what stays the same from one request to the next)
//!   and the screens it is shown on. `workspaces` is empty when xdph offered
//!   none. `relay` says the person may be offered "remember" (the relay
//!   answered, and keeps a preference for this app). `types` is the mask of
//!   the portal's source types the app asked for. It is 0 only when no relay
//!   said (the launcher does not know, and allows every kind); when the relay
//!   answered it is never 0: an app that gave no `types` asks for the
//!   default, monitors (1), and a 0 from the relay reads as 1.
//!   `REMEMBERED` is what the relay keeps for the app, one of
//!   `{"kind":"screen","id":S,"windowClass":""}`,
//!   `{"kind":"window","id":"","windowClass":S}`,
//!   `{"kind":"region","output":S,"rect":[X,Y,W,H]}` (the screen's name and the
//!   rectangle on it) or `{"kind":"workspace","name":S}`.
//! - shell to launcher, in answer: `{"v":1,"id":ID,"shown":true}` within two
//!   seconds, then `{"v":1,"id":ID,"chosen":{"target":S,"remember":BOOL}}` or
//!   `{"v":1,"id":ID,"cancelled":true}`; or `{"v":1,"id":ID,"busy":true}`
//!   when it is showing another request. `target` is `screen:<name>`,
//!   `window:<handle>`, `region:<screen>@<x>,<y>,<width>,<height>` or
//!   `workspace:<id>` (see `target.rs` for what is accepted).
//! - launcher to shell, when it gives up waiting: `{"v":1,"id":ID,"close":true}`.
//!
//! A line of the shell that is not valid JSON, has another version, or names
//! another id is not an answer to this request and is ignored.

use serde_json::{json, Value};

use crate::lists::{Screen, Workspace};

pub const VERSION: u64 = 1;

/// The app, as the relay names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub icon: String,
}

/// What the relay keeps for the app: the source the person chose last time
/// with "remember" on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remembered {
    /// A screen, by its name.
    Screen { id: String },
    /// A window, by its class.
    Window { class: String },
    /// A rectangle (`x`, `y`, width, height) of a screen, by the screen's name.
    Region { output: String, rect: [u32; 4] },
    /// A workspace, by its name (its id is good for one request only).
    Workspace { name: String },
}

impl Remembered {
    fn to_json(&self) -> Value {
        match self {
            Remembered::Screen { id } => json!({"kind": "screen", "id": id, "windowClass": ""}),
            Remembered::Window { class } => {
                json!({"kind": "window", "id": "", "windowClass": class})
            }
            Remembered::Region { output, rect } => {
                json!({"kind": "region", "output": output, "rect": rect})
            }
            Remembered::Workspace { name } => json!({"kind": "workspace", "name": name}),
        }
    }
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
    pub screens: &'a [Screen],
    pub workspaces: &'a [Workspace],
}

fn screen_json(screen: &Screen) -> Value {
    match screen.geometry {
        Some(g) => json!({
            "name": screen.name,
            "x": g.x,
            "y": g.y,
            "width": g.width,
            "height": g.height,
        }),
        None => json!({"name": screen.name}),
    }
}

/// The request as one line, newline included.
pub fn request_line(request: &Request<'_>) -> String {
    let app = request
        .app
        .as_ref()
        .map(|app| json!({"name": app.name, "icon": app.icon}));
    let remembered = request.remembered.as_ref().map(Remembered::to_json);
    let screens: Vec<Value> = request.screens.iter().map(screen_json).collect();
    let workspaces: Vec<Value> = request
        .workspaces
        .iter()
        .map(|w| json!({"id": w.id, "name": w.name, "outputs": w.outputs}))
        .collect();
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
        "screens": screens,
        "workspaces": workspaces,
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
    use crate::lists::Geometry;

    fn screens() -> Vec<Screen> {
        vec![
            Screen {
                name: "DP-2".to_string(),
                geometry: Some(Geometry {
                    x: 0,
                    y: 0,
                    width: 2560,
                    height: 1440,
                }),
            },
            Screen {
                name: "DP-1".to_string(),
                geometry: Some(Geometry {
                    x: -1920,
                    y: -120,
                    width: 1920,
                    height: 1080,
                }),
            },
            Screen {
                name: "HDMI-A-2".to_string(),
                geometry: None,
            },
        ]
    }

    fn workspaces() -> Vec<Workspace> {
        vec![
            Workspace {
                id: 7,
                name: "web".to_string(),
                outputs: vec!["DP-2".to_string(), "DP-1".to_string()],
            },
            Workspace {
                id: 9,
                name: "a \"quoted\"\tname".to_string(),
                outputs: Vec::new(),
            },
        ]
    }

    fn request<'a>(screens: &'a [Screen], workspaces: &'a [Workspace]) -> Request<'a> {
        Request {
            id: "42-1",
            token_default: true,
            relay: true,
            types: 3,
            app: Some(App {
                name: "Recorder".to_string(),
                icon: "recorder-icon".to_string(),
            }),
            remembered: Some(Remembered::Screen {
                id: "DP-2".to_string(),
            }),
            outputs: "4:DP-2:0:0:2560:1440;",
            windows: "42[HC>]kitty[HT>]a \"quoted\"\ttitle\nwith a break[HE>]0[HA>]",
            screens,
            workspaces,
        }
    }

    fn line_of(request: &Request<'_>) -> Value {
        serde_json::from_str(&request_line(request)).unwrap()
    }

    #[test]
    fn the_request_is_one_line_of_json_with_every_field() {
        let (screens, workspaces) = (screens(), workspaces());
        let line = request_line(&request(&screens, &workspaces));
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
                "screens": [
                    {"name": "DP-2", "x": 0, "y": 0, "width": 2560, "height": 1440},
                    {"name": "DP-1", "x": -1920, "y": -120, "width": 1920, "height": 1080},
                    {"name": "HDMI-A-2"},
                ],
                "workspaces": [
                    {"id": 7, "name": "web", "outputs": ["DP-2", "DP-1"]},
                    {"id": 9, "name": "a \"quoted\"\tname", "outputs": []},
                ],
            })
        );
    }

    #[test]
    fn the_current_form_of_the_request_is_still_there_whatever_is_added() {
        // A shell that knows nothing of screens and workspaces reads the
        // same request it always did.
        let value = line_of(&request(&[], &[]));
        for key in [
            "v",
            "id",
            "tokenDefault",
            "relay",
            "types",
            "app",
            "remembered",
            "outputs",
            "windows",
        ] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(value["outputs"], json!("4:DP-2:0:0:2560:1440;"));
        // No workspace is an empty list, and no screen the same.
        assert_eq!(value["screens"], json!([]));
        assert_eq!(value["workspaces"], json!([]));
    }

    #[test]
    fn without_the_relay_there_is_no_app_and_no_preference() {
        let (screens, workspaces) = (screens(), workspaces());
        let mut bare = request(&screens, &workspaces);
        bare.relay = false;
        bare.types = 0;
        bare.app = None;
        bare.remembered = None;
        let value = line_of(&bare);
        assert_eq!(value["relay"], json!(false));
        assert_eq!(value["types"], json!(0));
        assert_eq!(value["app"], Value::Null);
        assert_eq!(value["remembered"], Value::Null);
    }

    #[test]
    fn every_kind_of_preference_has_its_own_shape() {
        let (screens, workspaces) = (screens(), workspaces());
        for (remembered, expected) in [
            (
                Remembered::Screen {
                    id: "DP-2".to_string(),
                },
                json!({"kind": "screen", "id": "DP-2", "windowClass": ""}),
            ),
            (
                Remembered::Window {
                    class: "firefox".to_string(),
                },
                json!({"kind": "window", "id": "", "windowClass": "firefox"}),
            ),
            (
                Remembered::Region {
                    output: "DP-2".to_string(),
                    rect: [10, 20, 300, 200],
                },
                json!({"kind": "region", "output": "DP-2", "rect": [10, 20, 300, 200]}),
            ),
            (
                Remembered::Workspace {
                    name: "web".to_string(),
                },
                json!({"kind": "workspace", "name": "web"}),
            ),
        ] {
            let mut r = request(&screens, &workspaces);
            r.remembered = Some(remembered);
            assert_eq!(line_of(&r)["remembered"], expected);
        }
    }

    #[test]
    fn the_request_stays_one_line_whatever_the_names_hold() {
        let screens = vec![Screen {
            name: "DP\n-1\r\u{2028}".to_string(),
            geometry: None,
        }];
        let workspaces = vec![Workspace {
            id: 1,
            name: "a\nb".to_string(),
            outputs: vec!["x\ny".to_string()],
        }];
        let mut r = request(&screens, &workspaces);
        r.remembered = Some(Remembered::Workspace {
            name: "c\nd".to_string(),
        });
        let line = request_line(&r);
        assert_eq!(line.matches('\n').count(), 1);
        assert!(line.ends_with('\n'));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["workspaces"][0]["name"], json!("a\nb"));
        assert_eq!(value["remembered"]["name"], json!("c\nd"));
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
