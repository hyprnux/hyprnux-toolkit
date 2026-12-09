//! The live provider conformance lines of the standard
//! (`examples/provider-live/conformance.json` of the standard) sent to the
//! minimal live server: every request line in order, every answer compared
//! with the case's (each field the case gives must be there with that
//! value, an object may hold more, an array must hold every element it
//! lists, an empty object or array only asks for the type, a message and a
//! notice are never compared). The test is skipped when the standard's
//! folder is not there.

mod common;

use common::standard_file;
use hyprnux_settings_provider::{
    serve_live, Done, Invoke, LiveCode, LiveError, LiveHandler, Snapshot,
};
use serde_json::Value;

/// A provider that shows nothing and answers the one declared action,
/// `copy-id`.
struct CopyId;

impl LiveHandler for CopyId {
    fn snapshot(&mut self, _: &str, _: &str) -> Result<Snapshot, LiveError> {
        Ok(Snapshot::default())
    }

    fn invoke(&mut self, call: &Invoke) -> Result<Done, LiveError> {
        if call.action == "copy-id" {
            Ok(Done::default())
        } else {
            Err(LiveError::new(LiveCode::ActionUnknown, "not declared"))
        }
    }
}

/// Whether `got` holds everything `want` lists.
fn holds(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(want), Value::Object(got)) => want
            .iter()
            .all(|(key, want)| got.get(key).is_some_and(|got| holds(want, got))),
        (Value::Array(want), Value::Array(got)) => want
            .iter()
            .all(|want| got.iter().any(|got| holds(want, got))),
        (want, got) => want == got,
    }
}

#[test]
fn the_server_answers_every_conformance_case() {
    let Some(path) = standard_file("examples/provider-live/conformance.json") else {
        return;
    };
    let text = std::fs::read_to_string(&path).expect("the conformance file is readable");
    let file: Value = serde_json::from_str(&text).expect("the conformance file is JSON");
    let cases = file["cases"].as_array().expect("cases");
    assert!(!cases.is_empty());
    let mut input = String::new();
    for case in cases {
        input.push_str(case["request"].as_str().expect("a request line"));
        input.push('\n');
    }
    let mut out = Vec::new();
    serve_live(input.as_bytes(), &mut out, "copy-id", "1.0.0", &mut CopyId).expect("served");
    let answers: Vec<Value> = String::from_utf8(out)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("an answer line is JSON"))
        .collect();
    assert_eq!(answers.len(), cases.len(), "one answer per request");
    for (case, answer) in cases.iter().zip(&answers) {
        let name = case["name"].as_str().unwrap_or("?");
        assert!(
            holds(&case["answer"], answer),
            "{name}: wanted {}, got {answer}",
            case["answer"]
        );
    }
}
