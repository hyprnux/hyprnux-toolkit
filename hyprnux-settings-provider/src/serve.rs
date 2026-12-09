//! The provider side's loop: a provider written in Rust implements
//! [`Handler`] and calls [`serve`] on its standard input and output.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use serde_json::{Map, Value};

use crate::message::{bytes_to_result, choices_to_result, keys_to_result, values_to_result};
use crate::{write_line, Accepted, Choice, Edit, ErrorCode, Fault, Hello, Incoming, LineReader};
use crate::{Op, Request, Response, WireError};

/// What a provider does with each operation. Each gets the request's
/// format (one of [`Hello::formats`], [`serve`] answers the others with
/// [`ErrorCode::FormatUnsupported`]), its options and the file's bytes
/// (`None`: no file).
pub trait Handler {
    /// `hello`'s answer.
    fn hello(&self) -> Hello;

    /// Whether `bytes` can be rewritten without losing anything.
    fn accepts(
        &mut self,
        format: &str,
        options: &Value,
        bytes: Option<&[u8]>,
    ) -> Result<Accepted, WireError>;

    /// The value of each of `keys`, `None` for an absent one.
    fn get(
        &mut self,
        format: &str,
        options: &Value,
        bytes: Option<&[u8]>,
        keys: &[String],
    ) -> Result<BTreeMap<String, Option<Value>>, WireError>;

    /// Every key `bytes` holds. By default, not done.
    fn list(
        &mut self,
        _format: &str,
        _options: &Value,
        _bytes: Option<&[u8]>,
    ) -> Result<Vec<String>, WireError> {
        Err(WireError::new(ErrorCode::OpUnsupported, "list is not done"))
    }

    /// `bytes` with `edits` made, in order.
    fn apply(
        &mut self,
        format: &str,
        options: &Value,
        bytes: Option<&[u8]>,
        edits: &[Edit],
    ) -> Result<Vec<u8>, WireError>;

    /// `get`'s optional `defaults`: the value each of `keys` takes once its
    /// line is removed, `config_dir` the folder holding the page's file
    /// when the request gives it. By default, none (the field is left
    /// out).
    fn defaults(
        &mut self,
        _format: &str,
        _options: &Value,
        _bytes: Option<&[u8]>,
        _keys: &[String],
        _config_dir: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, WireError> {
        Ok(BTreeMap::new())
    }

    /// The values `key` may take, `config_dir` the folder holding the
    /// page's file. By default, not done (leave `choices` out of `ops`).
    fn choices(
        &mut self,
        _format: &str,
        _options: &Value,
        _bytes: Option<&[u8]>,
        _key: &str,
        _config_dir: &str,
    ) -> Result<Vec<Choice>, WireError> {
        Err(WireError::new(
            ErrorCode::OpUnsupported,
            "choices is not done",
        ))
    }
}

/// Answers every request read from `input` on `output`, one at a time,
/// until `input` ends. A request it can read but not do gets an error
/// answer (an unknown op, another protocol, a format it does not write, a
/// malformed `params`); a line it can't answer at all (no `id`, not an
/// object) ends the loop with its fault, as does a broken stream.
pub fn serve<R: BufRead, W: Write>(
    input: R,
    mut output: W,
    handler: &mut impl Handler,
) -> Result<(), Fault> {
    let mut lines = LineReader::new(input);
    let hello = handler.hello();
    while let Some(line) = lines.read()? {
        let answer = match Incoming::parse(&line)? {
            Incoming::Refused { id, error } => Response::Error { id, error },
            Incoming::Request(request) => {
                let id = request.id;
                match answer(&request, &hello, handler) {
                    Ok(result) => Response::Result { id, result },
                    Err(error) => Response::Error { id, error },
                }
            }
        };
        write_line(&mut output, &answer.to_value())?;
    }
    Ok(())
}

fn answer(
    request: &Request,
    hello: &Hello,
    handler: &mut impl Handler,
) -> Result<Map<String, Value>, WireError> {
    let malformed = |fault: Fault| WireError::new(ErrorCode::Internal, fault.to_string());
    if request.op == Op::Hello {
        return Ok(hello.to_result());
    }
    if !hello.ops.contains(&request.op) {
        return Err(WireError::new(
            ErrorCode::OpUnsupported,
            format!("{} is not done", request.op),
        ));
    }
    let format = request.format().map_err(malformed)?;
    if !hello.formats.iter().any(|f| f == format) {
        return Err(WireError::new(
            ErrorCode::FormatUnsupported,
            format!("no format {format:?}"),
        ));
    }
    let options = request.options().map_err(malformed)?;
    let bytes = request.bytes().map_err(malformed)?;
    let bytes = bytes.as_deref();
    match request.op {
        Op::Hello => unreachable!("answered above"),
        Op::Accepts => Ok(handler.accepts(format, options, bytes)?.to_result()),
        Op::Get => {
            let keys = request.keys().map_err(malformed)?;
            let mut values = handler.get(format, options, bytes, &keys)?;
            // Every key asked for, and only those.
            values.retain(|key, _| keys.contains(key));
            for key in &keys {
                values.entry(key.clone()).or_insert(None);
            }
            let mut result = values_to_result(&values);
            let config_dir = request.config_dir_if_any().map_err(malformed)?;
            let mut defaults = handler.defaults(format, options, bytes, &keys, config_dir)?;
            defaults.retain(|key, value| keys.contains(key) && !value.is_null());
            if !defaults.is_empty() {
                result.insert(
                    "defaults".into(),
                    Value::Object(defaults.into_iter().collect()),
                );
            }
            Ok(result)
        }
        Op::Choices => {
            let key = request.key().map_err(malformed)?;
            let config_dir = request.config_dir().map_err(malformed)?;
            Ok(choices_to_result(
                &handler.choices(format, options, bytes, key, config_dir)?,
            ))
        }
        Op::List => Ok(keys_to_result(&handler.list(format, options, bytes)?)),
        Op::Apply => {
            let edits = request.edits().map_err(malformed)?;
            Ok(bytes_to_result(
                &handler.apply(format, options, bytes, &edits)?,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Call;
    use serde_json::json;

    /// A provider of `key=value` lines, enough to drive the loop.
    struct Lines;

    fn pairs(bytes: Option<&[u8]>) -> Vec<(String, String)> {
        String::from_utf8_lossy(bytes.unwrap_or_default())
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    impl Handler for Lines {
        fn hello(&self) -> Hello {
            Hello {
                protocol: 1,
                name: "lines".into(),
                version: "1".into(),
                formats: vec!["kvtest".into()],
                ops: vec![Op::Accepts, Op::Get, Op::Apply],
                preserves_comments: false,
            }
        }
        fn accepts(&mut self, _: &str, _: &Value, _: Option<&[u8]>) -> Result<Accepted, WireError> {
            Ok(Accepted {
                ok: true,
                reason: None,
            })
        }
        fn get(
            &mut self,
            _: &str,
            _: &Value,
            bytes: Option<&[u8]>,
            keys: &[String],
        ) -> Result<BTreeMap<String, Option<Value>>, WireError> {
            let pairs = pairs(bytes);
            let mut values: BTreeMap<_, _> = keys
                .iter()
                .map(|key| {
                    let found = pairs.iter().find(|(k, _)| k == key);
                    (key.clone(), found.map(|(_, v)| Value::from(v.as_str())))
                })
                .collect();
            values.insert("not-asked".into(), Some(json!(1)));
            Ok(values)
        }
        fn apply(
            &mut self,
            _: &str,
            _: &Value,
            bytes: Option<&[u8]>,
            edits: &[Edit],
        ) -> Result<Vec<u8>, WireError> {
            let mut pairs = pairs(bytes);
            for edit in edits {
                pairs.retain(|(k, _)| k != edit.key());
                if let Edit::Set { key, value } = edit {
                    let Value::String(value) = value else {
                        return Err(WireError::new(ErrorCode::ValueInvalid, "a string")
                            .with_key(key.as_str()));
                    };
                    pairs.push((key.clone(), value.clone()));
                }
            }
            Ok(pairs
                .iter()
                .map(|(k, v)| format!("{k}={v}\n"))
                .collect::<String>()
                .into_bytes())
        }
    }

    fn run(input: &str) -> (Result<(), Fault>, Vec<Value>) {
        let mut out = Vec::new();
        let done = serve(input.as_bytes(), &mut out, &mut Lines);
        let answers = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (done, answers)
    }

    fn line(call: Call<'_>, id: u64) -> String {
        format!("{}\n", call.request(id).unwrap())
    }

    #[test]
    fn a_batch_is_answered_request_by_request() {
        let options = json!({});
        let keys = ["a".to_string(), "b".to_string()];
        let edits = [Edit::Set {
            key: "b".into(),
            value: json!("2"),
        }];
        let input = [
            line(
                Call::Hello {
                    engine: "hyprnux-settings/test",
                },
                0,
            ),
            line(
                Call::Get {
                    format: "kvtest",
                    options: &options,
                    bytes: Some(b"a=1\n"),
                    keys: &keys,
                    config_dir: None,
                },
                1,
            ),
            line(
                Call::Apply {
                    format: "kvtest",
                    options: &options,
                    bytes: Some(b"a=1\n"),
                    edits: &edits,
                },
                2,
            ),
        ]
        .concat();
        let (done, answers) = run(&input);
        assert_eq!(done, Ok(()));
        assert_eq!(answers[0]["result"]["formats"], json!(["kvtest"]));
        assert_eq!(
            answers[1],
            json!({"id": 1, "result": {"values": {"a": "1", "b": null}}})
        );
        assert_eq!(
            crate::decode_bytes(&answers[2]["result"]["bytes"]).unwrap(),
            Some(b"a=1\nb=2\n".to_vec())
        );
    }

    #[test]
    fn requests_it_cannot_do_get_error_answers() {
        let options = json!({});
        let input = [
            "{\"hyprnuxProvider\":1,\"id\":0,\"op\":\"rename\",\"params\":{}}\n".to_string(),
            "{\"hyprnuxProvider\":2,\"id\":1,\"op\":\"hello\",\"params\":{}}\n".to_string(),
            line(
                Call::List {
                    format: "kvtest",
                    options: &options,
                    bytes: None,
                },
                2,
            ),
            line(
                Call::Accepts {
                    format: "other",
                    options: &options,
                    bytes: None,
                },
                3,
            ),
            "{\"hyprnuxProvider\":1,\"id\":4,\"op\":\"accepts\",\"params\":{\"format\":\"kvtest\",\"options\":{},\"bytes\":\"!\"}}\n".to_string(),
            line(
                Call::Apply {
                    format: "kvtest",
                    options: &options,
                    bytes: None,
                    edits: &[Edit::Set {
                        key: "a".into(),
                        value: json!(1),
                    }],
                },
                5,
            ),
        ]
        .concat();
        let (done, answers) = run(&input);
        assert_eq!(done, Ok(()));
        let codes: Vec<_> = answers
            .iter()
            .map(|a| (a["id"].clone(), a["error"]["code"].clone()))
            .collect();
        assert_eq!(
            codes,
            [
                (json!(0), json!("op.unsupported")),
                (json!(1), json!("protocol.unsupported")),
                (json!(2), json!("op.unsupported")),
                (json!(3), json!("format.unsupported")),
                (json!(4), json!("internal")),
                (json!(5), json!("value.invalid")),
            ]
        );
        assert_eq!(answers[5]["error"]["key"], json!("a"));
    }

    /// [`Lines`] with `choices` and `get`'s `defaults`.
    struct Presets;

    impl Handler for Presets {
        fn hello(&self) -> Hello {
            let mut hello = Lines.hello();
            hello.ops.push(Op::Choices);
            hello
        }
        fn accepts(&mut self, f: &str, o: &Value, b: Option<&[u8]>) -> Result<Accepted, WireError> {
            Lines.accepts(f, o, b)
        }
        fn get(
            &mut self,
            f: &str,
            o: &Value,
            b: Option<&[u8]>,
            keys: &[String],
        ) -> Result<BTreeMap<String, Option<Value>>, WireError> {
            Lines.get(f, o, b, keys)
        }
        fn apply(
            &mut self,
            f: &str,
            o: &Value,
            b: Option<&[u8]>,
            edits: &[Edit],
        ) -> Result<Vec<u8>, WireError> {
            Lines.apply(f, o, b, edits)
        }
        fn defaults(
            &mut self,
            _: &str,
            _: &Value,
            _: Option<&[u8]>,
            _: &[String],
            config_dir: Option<&str>,
        ) -> Result<BTreeMap<String, Value>, WireError> {
            let b = config_dir.map_or_else(|| json!("9"), |dir| json!(format!("9@{dir}")));
            Ok([("b".to_string(), b), ("z".to_string(), json!(1))].into())
        }
        fn choices(
            &mut self,
            _: &str,
            _: &Value,
            _: Option<&[u8]>,
            key: &str,
            config_dir: &str,
        ) -> Result<Vec<Choice>, WireError> {
            Ok(vec![Choice {
                value: json!(format!("{key}@{config_dir}")),
                label: None,
                labels: BTreeMap::new(),
                level: Some("user".into()),
            }])
        }
    }

    #[test]
    fn choices_and_defaults_are_answered_when_done() {
        let options = json!({});
        let keys = ["a".to_string(), "b".to_string()];
        let input = [
            line(
                Call::Get {
                    format: "kvtest",
                    options: &options,
                    bytes: Some(b"a=1\n"),
                    keys: &keys,
                    config_dir: None,
                },
                0,
            ),
            line(
                Call::Choices {
                    format: "kvtest",
                    options: &options,
                    bytes: None,
                    key: "b",
                    config_dir: "/c",
                },
                1,
            ),
            line(
                Call::Get {
                    format: "kvtest",
                    options: &options,
                    bytes: Some(b"a=1\n"),
                    keys: &keys,
                    config_dir: Some("/c"),
                },
                2,
            ),
        ]
        .concat();
        let mut out = Vec::new();
        assert_eq!(serve(input.as_bytes(), &mut out, &mut Presets), Ok(()));
        let answers: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            answers[0],
            json!({"id": 0, "result": {"values": {"a": "1", "b": null}, "defaults": {"b": "9"}}})
        );
        // The folder reaches `defaults` when `get` carries it.
        assert_eq!(
            answers[2],
            json!({"id": 2, "result": {"values": {"a": "1", "b": null}, "defaults": {"b": "9@/c"}}})
        );
        assert_eq!(
            answers[1],
            json!({"id": 1, "result": {"choices": [{"value": "b@/c", "level": "user"}]}})
        );
        // A provider that does not do it answers `op.unsupported`.
        let (_, refused) = run(&line(
            Call::Choices {
                format: "kvtest",
                options: &options,
                bytes: None,
                key: "b",
                config_dir: "/c",
            },
            0,
        ));
        assert_eq!(refused[0]["error"]["code"], json!("op.unsupported"));
    }

    #[test]
    fn a_line_without_an_id_ends_the_loop() {
        let (done, answers) = run("{\"op\":\"hello\"}\n");
        assert!(matches!(done, Err(Fault::Shape(_))));
        assert!(answers.is_empty());
    }
}
