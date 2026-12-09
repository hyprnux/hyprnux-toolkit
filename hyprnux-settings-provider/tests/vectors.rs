//! The protocol vectors of `tests/vectors/provider-protocol-v1.json`
//! (requests byte for byte, answers, the handshake, each operation's
//! result, the framing), and the published example batch of the standard
//! (`examples/documents/provider-session.json` of the standard, skipped
//! when the standard's folder is not there) read back through the codec.

mod common;

use std::path::Path;

use common::standard_file;

use hyprnux_settings_provider::message::{bytes_from_result, keys_from_result, values_from_result};
use hyprnux_settings_provider::{
    Accepted, Call, Edit, Fault, Hello, HelloRefusal, Incoming, LineReader, Op, Response,
};
use serde_json::{json, Map, Value};

fn vectors() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/provider-protocol-v1.json");
    serde_json::from_slice(&std::fs::read(&path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn table<'a>(vectors: &'a Value, name: &str) -> &'a [Value] {
    vectors[name]
        .as_array()
        .unwrap_or_else(|| panic!("no table {name}"))
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().expect("an object").clone()
}

/// The vectors' name of a fault.
fn kind(fault: &Fault) -> &'static str {
    match fault {
        Fault::LineTooLong(_) => "lineTooLong",
        Fault::Truncated => "truncated",
        Fault::NotUtf8 => "notUtf8",
        Fault::NotJson(_) => "notJson",
        Fault::NotObject => "notObject",
        Fault::Shape(_) => "shape",
        Fault::Bytes(_) => "bytes",
        Fault::Io(_) => "io",
    }
}

/// A vector's call, with its owned parts, and the request it makes.
fn request_of(call: &Value, id: u64) -> Result<Value, Fault> {
    let op = Op::parse(call["op"].as_str().unwrap()).unwrap();
    let format = call["format"].as_str().unwrap_or_default();
    let options = call.get("options").cloned().unwrap_or(json!({}));
    let bytes: Option<Vec<u8>> = match (call.get("bytes"), call.get("bytesOfSize")) {
        (_, Some(size)) => Some(vec![b'x'; size.as_u64().unwrap() as usize]),
        (Some(Value::String(text)), _) => Some(text.as_bytes().to_vec()),
        _ => None,
    };
    let keys: Vec<String> = call["keys"]
        .as_array()
        .map(|keys| {
            keys.iter()
                .map(|k| k.as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default();
    // Read as given, never checked: the codec's own check is on trial.
    let edits: Vec<Edit> = call["edits"]
        .as_array()
        .map(|edits| {
            edits
                .iter()
                .map(|edit| {
                    let key = edit["key"].as_str().unwrap().to_string();
                    match edit.get("value") {
                        Some(value) => Edit::Set {
                            key,
                            value: value.clone(),
                        },
                        None => Edit::Delete { key },
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let bytes = bytes.as_deref();
    let call = match op {
        Op::Hello => Call::Hello {
            engine: call["engine"].as_str().unwrap(),
        },
        Op::Accepts => Call::Accepts {
            format,
            options: &options,
            bytes,
        },
        Op::Get => Call::Get {
            format,
            options: &options,
            bytes,
            keys: &keys,
            config_dir: call["configDir"].as_str(),
        },
        Op::List => Call::List {
            format,
            options: &options,
            bytes,
        },
        Op::Apply => Call::Apply {
            format,
            options: &options,
            bytes,
            edits: &edits,
        },
        Op::Choices => Call::Choices {
            format,
            options: &options,
            bytes,
            key: call["key"].as_str().unwrap_or_default(),
            config_dir: call["configDir"].as_str().unwrap_or_default(),
        },
    };
    call.request(id)
}

#[test]
fn requests_are_written_byte_for_byte() {
    let vectors = vectors();
    for case in table(&vectors, "requests") {
        let name = case["name"].as_str().unwrap();
        let request = request_of(&case["call"], case["id"].as_u64().unwrap()).unwrap();
        let mut line = Vec::new();
        hyprnux_settings_provider::write_line(&mut line, &request).unwrap();
        assert_eq!(
            String::from_utf8(line).unwrap(),
            format!("{}\n", case["line"].as_str().unwrap()),
            "{name}"
        );
        // And a provider reads it back as the same request.
        let Incoming::Request(read) = Incoming::parse(&request).unwrap() else {
            panic!("{name}: refused")
        };
        assert_eq!(read.id, case["id"].as_u64().unwrap(), "{name}");
        assert_eq!(read.op.as_str(), case["call"]["op"], "{name}");
        if read.op == Op::Apply {
            assert_eq!(
                read.edits().unwrap().len(),
                case["call"]["edits"].as_array().unwrap().len()
            );
        }
    }
}

#[test]
fn calls_that_break_a_rule_are_never_sent() {
    let vectors = vectors();
    for case in table(&vectors, "refusedCalls") {
        let name = case["name"].as_str().unwrap();
        let fault = request_of(&case["call"], 0).expect_err(name);
        assert_eq!(kind(&fault), case["fault"], "{name}: {fault}");
    }
}

#[test]
fn answers_are_read_or_refused() {
    let vectors = vectors();
    for case in table(&vectors, "answers") {
        let name = case["name"].as_str().unwrap();
        let line: Value = serde_json::from_str(case["line"].as_str().unwrap()).unwrap();
        match Response::parse(&line) {
            Ok(response) => {
                let expect = case.get("expect").unwrap_or_else(|| panic!("{name}: read"));
                assert_eq!(response.to_value(), *expect, "{name}");
            }
            Err(fault) => assert_eq!(kind(&fault), case["fault"], "{name}: {fault}"),
        }
    }
}

#[test]
fn hello_is_read_and_checked() {
    let vectors = vectors();
    for case in table(&vectors, "hello") {
        let name = case["name"].as_str().unwrap();
        let format = case["format"].as_str().unwrap();
        let got = match Hello::from_result(&object(&case["result"])) {
            Err(_) => "fault".to_string(),
            Ok(hello) => match hello.check(format) {
                Ok(()) => "ok".to_string(),
                Err(HelloRefusal::Protocol(_)) => "protocol".to_string(),
                Err(HelloRefusal::Format(_)) => "format".to_string(),
                Err(HelloRefusal::Op(op)) => format!("op:{op}"),
            },
        };
        assert_eq!(got, case["expect"].as_str().unwrap(), "{name}");
    }
}

#[test]
fn each_operation_result_is_read_or_refused() {
    let vectors = vectors();
    for case in table(&vectors, "results") {
        let name = case["name"].as_str().unwrap();
        let result = object(&case["result"]);
        let read: Result<Value, Fault> = match case["op"].as_str().unwrap() {
            "accepts" => Accepted::from_result(&result).map(|a| Value::Object(a.to_result())),
            "get" => {
                let keys: Vec<String> = case["keys"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| k.as_str().unwrap().to_string())
                    .collect();
                values_from_result(&result, &keys).map(|values| {
                    Value::Object(
                        values
                            .into_iter()
                            .map(|(k, v)| (k, v.unwrap_or(Value::Null)))
                            .collect(),
                    )
                })
            }
            "list" => keys_from_result(&result).map(Value::from),
            "apply" => bytes_from_result(&result)
                .map(|bytes| Value::from(String::from_utf8(bytes).unwrap())),
            op => panic!("{name}: no op {op}"),
        };
        match read {
            Ok(value) => assert_eq!(
                value,
                *case.get("expect").unwrap_or_else(|| panic!("{name}: read")),
                "{name}"
            ),
            Err(fault) => assert_eq!(kind(&fault), case["fault"], "{name}: {fault}"),
        }
    }
}

#[test]
fn lines_are_framed_and_bounded() {
    let vectors = vectors();
    for case in table(&vectors, "framing") {
        let name = case["name"].as_str().unwrap();
        let input = case["input"].as_str().unwrap().as_bytes();
        let limit = case["limit"].as_u64().unwrap() as usize;
        let mut reader = LineReader::with_limit(input, limit);
        let mut got = Vec::new();
        loop {
            match reader.read() {
                Ok(Some(value)) => got.push(value),
                Ok(None) => {
                    got.push(json!("end"));
                    break;
                }
                Err(fault) => {
                    got.push(json!(kind(&fault)));
                    break;
                }
            }
        }
        assert_eq!(Value::from(got), case["expect"], "{name}");
    }
}

/// The batch the published standard shows, line by line: each request is
/// what [`Call::request`] writes for it, each answer reads.
#[test]
fn the_published_example_batch_reads_through_the_codec() {
    let Some(path) = standard_file("examples/documents/provider-session.json") else {
        return;
    };
    let session: Vec<Value> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(!session.is_empty());
    let mut next_id = 0;
    for line in &session {
        if line.get("op").is_some() {
            let Incoming::Request(request) = Incoming::parse(line).unwrap() else {
                panic!("{line}: refused")
            };
            assert_eq!(request.id, next_id, "ids start at 0 and grow by 1");
            next_id += 1;
            let options = request.options().cloned().unwrap_or(json!({}));
            let bytes = request.bytes().ok().flatten();
            let keys = request.keys().unwrap_or_default();
            let edits = request.edits().unwrap_or_default();
            let format = request.format().unwrap_or_default();
            let call = match request.op {
                Op::Hello => Call::Hello {
                    engine: request.params["engine"].as_str().unwrap(),
                },
                Op::Accepts => Call::Accepts {
                    format,
                    options: &options,
                    bytes: bytes.as_deref(),
                },
                Op::Get => Call::Get {
                    format,
                    options: &options,
                    bytes: bytes.as_deref(),
                    keys: &keys,
                    config_dir: request.config_dir_if_any().unwrap_or_default(),
                },
                Op::List => Call::List {
                    format,
                    options: &options,
                    bytes: bytes.as_deref(),
                },
                Op::Apply => Call::Apply {
                    format,
                    options: &options,
                    bytes: bytes.as_deref(),
                    edits: &edits,
                },
                Op::Choices => Call::Choices {
                    format,
                    options: &options,
                    bytes: bytes.as_deref(),
                    key: request.key().unwrap_or_default(),
                    config_dir: request.config_dir().unwrap_or_default(),
                },
            };
            assert_eq!(call.request(request.id).unwrap(), *line);
        } else {
            let response = Response::parse(line).unwrap();
            assert_eq!(response.id() + 1, next_id, "answers the last request");
            if response.id() == 0 {
                let Response::Result { result, .. } = &response else {
                    panic!("hello failed")
                };
                Hello::from_result(result)
                    .unwrap()
                    .check("keyfile")
                    .unwrap();
            }
        }
    }
}

/// Whether `found` holds everything `expected` gives: an object's fields,
/// recursively; an array's elements, in any order among others.
fn holds(found: &Value, expected: &Value) -> bool {
    match (found, expected) {
        (Value::Object(found), Value::Object(expected)) => expected
            .iter()
            .all(|(key, value)| found.get(key).is_some_and(|f| holds(f, value))),
        (Value::Array(found), Value::Array(expected)) => expected
            .iter()
            .all(|value| found.iter().any(|f| holds(f, value))),
        _ => found == expected,
    }
}

/// The least provider of `myfmt`: every file is accepted, every key is
/// absent, an apply gives the content back.
struct Least;

impl hyprnux_settings_provider::Handler for Least {
    fn hello(&self) -> Hello {
        Hello {
            protocol: 1,
            name: "least".into(),
            version: "1".into(),
            formats: vec!["myfmt".into()],
            ops: vec![Op::Accepts, Op::Get, Op::Apply],
            preserves_comments: true,
        }
    }
    fn accepts(
        &mut self,
        _: &str,
        _: &Value,
        _: Option<&[u8]>,
    ) -> Result<Accepted, hyprnux_settings_provider::WireError> {
        Ok(Accepted {
            ok: true,
            reason: None,
        })
    }
    fn get(
        &mut self,
        _: &str,
        _: &Value,
        _: Option<&[u8]>,
        keys: &[String],
    ) -> Result<
        std::collections::BTreeMap<String, Option<Value>>,
        hyprnux_settings_provider::WireError,
    > {
        Ok(keys.iter().map(|key| (key.clone(), None)).collect())
    }
    fn apply(
        &mut self,
        _: &str,
        _: &Value,
        bytes: Option<&[u8]>,
        _: &[Edit],
    ) -> Result<Vec<u8>, hyprnux_settings_provider::WireError> {
        Ok(bytes.unwrap_or_default().to_vec())
    }
}

/// The published conformance lines (`examples/provider-protocol/
/// conformance.json` of the standard) hold for the `serve` loop.
#[test]
fn the_published_conformance_lines_hold_for_serve() {
    let Some(path) = standard_file("examples/provider-protocol/conformance.json") else {
        return;
    };
    let conformance: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let cases = table(&conformance, "cases");
    let input: String = cases
        .iter()
        .map(|case| format!("{}\n", case["request"].as_str().unwrap()))
        .collect();
    let mut output = Vec::new();
    hyprnux_settings_provider::serve(input.as_bytes(), &mut output, &mut Least).unwrap();
    let answers: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(answers.len(), cases.len());
    for (case, answer) in cases.iter().zip(&answers) {
        assert!(holds(answer, &case["answer"]), "{}: {answer}", case["name"]);
    }
}
