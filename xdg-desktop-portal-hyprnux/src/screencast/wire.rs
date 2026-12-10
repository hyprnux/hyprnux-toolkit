//! The D-Bus side of the data: reading what the portal and the backend send
//! (`SelectSources` options, `Start` results) into the plain types of
//! [`crate::decision`], and building the restore data the backend gets back.
//!
//! The restore data is the backend's own: `(suv)` = provider, version of its
//! format, private payload. The relay holds the payload (for a few seconds, in
//! memory) as the bytes of its D-Bus serialization and only looks inside for
//! two facts a user could read on screen: the output name and the window
//! class, when the payload is a dictionary that has them.

use std::collections::HashMap;

use zbus::zvariant::serialized::{Context, Data};
use zbus::zvariant::{to_bytes, Endian, OwnedValue, StructureBuilder, Value};

use crate::decision::{
    is_one_known_type, Asked, Grant, Outcome, Persist, Restore, Target, MAX_PROVIDER_LEN,
    MAX_RESTORE_DATA, MAX_TARGET_TEXT_LEN, SOURCE_MONITOR, SOURCE_WINDOW,
};

/// `v` wrappers peeled off: a value inside `a{sv}` or a `v` field may be
/// wrapped any number of times.
pub fn plain<'a, 'b>(mut value: &'a Value<'b>) -> &'a Value<'b> {
    while let Value::Value(inner) = value {
        value = inner;
    }
    value
}

pub fn as_u32(value: &Value<'_>) -> Option<u32> {
    match plain(value) {
        Value::U32(n) => Some(*n),
        _ => None,
    }
}

pub fn as_bool(value: &Value<'_>) -> Option<bool> {
    match plain(value) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

pub fn as_str<'a>(value: &'a Value<'_>) -> Option<&'a str> {
    match plain(value) {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

/// `text` without control characters, cut to at most `max_bytes` bytes on a
/// character boundary. For anything shown to the user or written to the file.
pub fn clean_text(text: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// What the app asked in `SelectSources`. Anything malformed becomes
/// [`Asked::INVALID`], which never matches a granted question.
pub fn asked_from(options: &HashMap<String, OwnedValue>) -> Asked {
    let types = match options.get("types") {
        None => Asked::DEFAULT.types,
        Some(value) => match as_u32(value) {
            Some(types) => types,
            None => return Asked::INVALID,
        },
    };
    let multiple = match options.get("multiple") {
        None => false,
        Some(value) => match as_bool(value) {
            Some(multiple) => multiple,
            None => return Asked::INVALID,
        },
    };
    Asked { types, multiple }
}

/// The `persist_mode` the app asked for (0 when it said nothing).
pub fn persist_mode_from(options: &HashMap<String, OwnedValue>) -> u32 {
    options
        .get("persist_mode")
        .and_then(|v| as_u32(v))
        .unwrap_or(0)
}

fn context() -> Context {
    Context::new_dbus(Endian::Little, 0)
}

/// The restore data of a `(suv)` value, in the plain form the relay keeps.
/// `None` for anything else, or anything too big or carrying descriptors.
pub fn restore_from_value(value: &Value<'_>) -> Option<Restore> {
    let Value::Structure(structure) = plain(value) else {
        return None;
    };
    let [provider, version, data] = structure.fields() else {
        return None;
    };
    let provider = as_str(provider)?;
    let version = as_u32(version)?;
    if provider.is_empty() || provider.len() > MAX_PROVIDER_LEN {
        return None;
    }
    let bytes = to_bytes(context(), plain(data)).ok()?;
    if !bytes.fds().is_empty() || bytes.bytes().len() > MAX_RESTORE_DATA {
        return None;
    }
    Some(Restore {
        provider: provider.to_string(),
        version,
        data: bytes.bytes().to_vec(),
    })
}

/// The `(suv)` value for `restore`, to hand to the backend. `None` when the
/// payload does not read back (a damaged file).
pub fn restore_to_value(restore: &Restore) -> Option<OwnedValue> {
    if restore.data.len() > MAX_RESTORE_DATA {
        return None;
    }
    let data = Data::new(restore.data.clone(), context());
    let (inner, used): (OwnedValue, usize) = data.deserialize().ok()?;
    if used != restore.data.len() {
        return None;
    }
    let inner: Value<'static> = inner.into();
    let structure = StructureBuilder::new()
        .add_field(restore.provider.clone())
        .add_field(restore.version)
        .append_field(Value::Value(Box::new(inner)))
        .build()
        .ok()?;
    OwnedValue::try_from(Value::Structure(structure)).ok()
}

/// The text under `key` in the private payload of a `(suv)` restore value,
/// when the payload is a dictionary with a string there. Best effort: the
/// payload is the backend's own and its keys are not a contract.
fn payload_text(restore_data: &Value<'_>, key: &str) -> Option<String> {
    let Value::Structure(structure) = plain(restore_data) else {
        return None;
    };
    let Value::Dict(dict) = plain(structure.fields().get(2)?) else {
        return None;
    };
    dict.iter()
        .find(|(k, _)| as_str(k) == Some(key))
        .and_then(|(_, value)| as_str(value))
        .map(str::to_string)
}

/// What a picker needs to find a source again, from the facts the backend
/// gave: the output name (`output` of the restore payload, else the stream's
/// `mapping_id` or `id` for a monitor) and the window class (`windowClass`).
fn target_from(kind: u32, restore_data: &Value<'_>, stream_id: Option<String>) -> Target {
    let clean = |text: Option<String>| clean_text(&text.unwrap_or_default(), MAX_TARGET_TEXT_LEN);
    let output = clean(
        payload_text(restore_data, "output")
            .filter(|o| !o.is_empty())
            .or_else(|| stream_id.filter(|_| kind == SOURCE_MONITOR)),
    );
    let class = clean(payload_text(restore_data, "windowClass"));
    let name = match kind {
        SOURCE_WINDOW if !class.is_empty() => class.clone(),
        _ if !output.is_empty() => output.clone(),
        _ => class.clone(),
    };
    Target {
        kind,
        output,
        class,
        name,
    }
}

/// `(source type, id)` of each stream of a `streams` value (`a(ua{sv})`).
fn streams(value: &Value<'_>) -> Option<Vec<(Option<u32>, Option<String>)>> {
    let Value::Array(array) = plain(value) else {
        return None;
    };
    let mut out = Vec::new();
    for item in array.inner() {
        let Value::Structure(stream) = plain(item) else {
            return None;
        };
        let Some(Value::Dict(props)) = stream.fields().get(1).map(plain) else {
            return None;
        };
        let mut source_type = None;
        let mut id = None;
        for (key, value) in props.iter() {
            match as_str(key) {
                Some("source_type") => source_type = as_u32(value),
                Some("id") | Some("mapping_id") => {
                    id = id.or_else(|| as_str(value).map(str::to_string))
                }
                _ => {}
            }
        }
        out.push((source_type, id));
    }
    Some(out)
}

/// What a `Start` answer means for memory. `asked` is what the app asked
/// before; a grant needs exactly one stream of one known type that was among
/// the types asked, and restore data from the backend.
pub fn outcome(response: u32, results: &HashMap<String, OwnedValue>, asked: Asked) -> Outcome {
    match response {
        0 => Outcome::Granted(grant_from(results, asked)),
        1 => Outcome::Cancelled,
        _ => Outcome::Refused,
    }
}

fn grant_from(results: &HashMap<String, OwnedValue>, asked: Asked) -> Option<(Grant, Persist)> {
    if !asked.is_valid() {
        return None;
    }
    let restore_value = results.get("restore_data")?;
    let restore = restore_from_value(restore_value)?;
    let persist = Persist::from_result(results.get("persist_mode").and_then(|v| as_u32(v)));
    let mut streams = streams(results.get("streams")?)?;
    if streams.len() != 1 {
        return None;
    }
    let (source_type, id) = streams.remove(0);
    let target_type =
        source_type.or_else(|| is_one_known_type(asked.types).then_some(asked.types))?;
    if !is_one_known_type(target_type) || asked.types & target_type == 0 {
        return None;
    }
    Some((
        Grant {
            asked,
            target: target_from(target_type, restore_value, id),
            restore,
        },
        persist,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::SOURCE_VIRTUAL;

    fn dict(pairs: &[(&str, Value<'static>)]) -> Value<'static> {
        let map: HashMap<String, Value<'static>> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        Value::from(map)
    }

    fn restore_value(output: &str) -> OwnedValue {
        let payload = dict(&[
            ("output", Value::from(output.to_string())),
            ("withCursor", Value::from(true)),
            ("timeIssued", Value::from(1_700_000_000u64)),
            ("token", Value::from(42u64)),
        ]);
        let structure = StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(payload)))
            .build()
            .unwrap();
        OwnedValue::try_from(Value::Structure(structure)).unwrap()
    }

    fn stream(source_type: Option<u32>, id: Option<&str>) -> Value<'static> {
        let mut pairs = Vec::new();
        if let Some(t) = source_type {
            pairs.push(("source_type", Value::from(t)));
        }
        if let Some(id) = id {
            pairs.push(("id", Value::from(id.to_string())));
        }
        let props = dict(&pairs);
        Value::Structure(
            StructureBuilder::new()
                .add_field(77u32)
                .append_field(props)
                .build()
                .unwrap(),
        )
    }

    fn streams_value(items: Vec<Value<'static>>) -> OwnedValue {
        OwnedValue::try_from(Value::from(items)).unwrap()
    }

    fn results(
        items: Vec<Value<'static>>,
        restore: Option<OwnedValue>,
        persist: Option<u32>,
    ) -> HashMap<String, OwnedValue> {
        let mut map = HashMap::new();
        map.insert("streams".to_string(), streams_value(items));
        if let Some(restore) = restore {
            map.insert("restore_data".to_string(), restore);
        }
        if let Some(mode) = persist {
            map.insert("persist_mode".to_string(), OwnedValue::from(mode));
        }
        map
    }

    fn monitor() -> Asked {
        Asked {
            types: SOURCE_MONITOR,
            multiple: false,
        }
    }

    #[test]
    fn restore_data_round_trips_to_the_same_value() {
        let original = restore_value("DP-2");
        let restore = restore_from_value(&original).expect("a (suv) is read");
        assert_eq!(restore.provider, "hyprland");
        assert_eq!(restore.version, 3);
        assert!(!restore.data.is_empty());
        let rebuilt = restore_to_value(&restore).expect("and built again");
        assert_eq!(rebuilt.value_signature().to_string(), "(suv)");
        // Compared as bytes on the wire: the same marshalled value.
        let wire = |value: &OwnedValue| to_bytes(context(), value).unwrap().bytes().to_vec();
        assert_eq!(wire(&rebuilt), wire(&original));
    }

    #[test]
    fn restore_data_that_is_not_a_suv_is_refused() {
        for value in [
            OwnedValue::from(3u32),
            OwnedValue::try_from(Value::from("x")).unwrap(),
            OwnedValue::try_from(Value::Structure(
                StructureBuilder::new().add_field(1u32).build().unwrap(),
            ))
            .unwrap(),
            // Empty provider.
            OwnedValue::try_from(Value::Structure(
                StructureBuilder::new()
                    .add_field(String::new())
                    .add_field(1u32)
                    .append_field(Value::Value(Box::new(Value::from(1u32))))
                    .build()
                    .unwrap(),
            ))
            .unwrap(),
        ] {
            assert_eq!(restore_from_value(&value), None, "{value:?}");
        }
    }

    #[test]
    fn oversized_restore_data_is_refused_both_ways() {
        let big = "x".repeat(MAX_RESTORE_DATA + 1);
        let structure = StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(Value::from(big))))
            .build()
            .unwrap();
        let value = OwnedValue::try_from(Value::Structure(structure)).unwrap();
        assert_eq!(restore_from_value(&value), None);
        let too_big = Restore {
            provider: "hyprland".to_string(),
            version: 3,
            data: vec![0; MAX_RESTORE_DATA + 1],
        };
        assert_eq!(restore_to_value(&too_big), None);
    }

    #[test]
    fn damaged_restore_payload_does_not_read_back() {
        for data in [vec![], vec![0xff, 0x00, 0x13], vec![1, 2, 3, 4, 5, 6, 7, 8]] {
            let damaged = Restore {
                provider: "hyprland".to_string(),
                version: 3,
                data,
            };
            assert_eq!(restore_to_value(&damaged), None, "{damaged:?}");
        }
        // Trailing bytes after a valid payload are damage too.
        let mut ok = restore_from_value(&restore_value("DP-2")).unwrap();
        ok.data.extend_from_slice(&[0, 0]);
        assert_eq!(restore_to_value(&ok), None);
    }

    #[test]
    fn asked_defaults_and_malformed_values() {
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        assert_eq!(asked_from(&options), Asked::DEFAULT);
        options.insert("types".to_string(), OwnedValue::from(3u32));
        options.insert("multiple".to_string(), OwnedValue::from(true));
        assert_eq!(
            asked_from(&options),
            Asked {
                types: 3,
                multiple: true
            }
        );
        options.insert("types".to_string(), OwnedValue::from(true));
        assert_eq!(asked_from(&options), Asked::INVALID);
        options.insert("types".to_string(), OwnedValue::from(1u32));
        options.insert("multiple".to_string(), OwnedValue::from(1u32));
        assert_eq!(asked_from(&options), Asked::INVALID);
    }

    #[test]
    fn persist_mode_of_the_options() {
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        assert_eq!(persist_mode_from(&options), 0);
        options.insert("persist_mode".to_string(), OwnedValue::from(2u32));
        assert_eq!(persist_mode_from(&options), 2);
        options.insert("persist_mode".to_string(), OwnedValue::from(true));
        assert_eq!(persist_mode_from(&options), 0);
    }

    #[test]
    fn one_monitor_stream_with_restore_data_is_a_grant() {
        let res = results(
            vec![stream(Some(SOURCE_MONITOR), None)],
            Some(restore_value("DP-2")),
            Some(2),
        );
        let Outcome::Granted(Some((grant, persist))) = outcome(0, &res, monitor()) else {
            panic!("a grant is expected");
        };
        assert_eq!(persist, Persist::Always);
        assert_eq!(grant.target.kind, SOURCE_MONITOR);
        assert_eq!(grant.target.output, "DP-2");
        assert_eq!(grant.target.name, "DP-2");
        assert!(grant.target.class.is_empty());
        assert_eq!(grant.asked, monitor());
        assert_eq!(grant.restore.provider, "hyprland");
    }

    #[test]
    fn a_window_grant_carries_the_class_and_no_output() {
        let payload = dict(&[
            ("windowClass", Value::from("firefox".to_string())),
            ("windowHandle", Value::from(77u64)),
            ("output", Value::from(String::new())),
        ]);
        let structure = StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(payload)))
            .build()
            .unwrap();
        let restore = OwnedValue::try_from(Value::Structure(structure)).unwrap();
        let res = results(
            vec![stream(Some(SOURCE_WINDOW), None)],
            Some(restore),
            Some(2),
        );
        let window = Asked {
            types: SOURCE_WINDOW,
            multiple: false,
        };
        let Outcome::Granted(Some((grant, _))) = outcome(0, &res, window) else {
            panic!("a grant is expected");
        };
        assert_eq!(grant.target.kind, SOURCE_WINDOW);
        assert_eq!(grant.target.class, "firefox");
        assert_eq!(grant.target.name, "firefox");
        assert!(grant.target.output.is_empty());
        assert!(grant.target.identifies());
    }

    #[test]
    fn a_stream_id_is_an_output_for_a_monitor_and_nothing_for_a_window() {
        let res = results(
            vec![stream(Some(SOURCE_WINDOW), Some("DP-3"))],
            Some(restore_value("")),
            Some(2),
        );
        let window = Asked {
            types: SOURCE_WINDOW,
            multiple: false,
        };
        let Outcome::Granted(Some((grant, _))) = outcome(0, &res, window) else {
            panic!("a grant is expected");
        };
        assert!(grant.target.output.is_empty(), "{:?}", grant.target);
        assert!(!grant.target.identifies());
    }

    #[test]
    fn the_target_name_falls_back_to_the_stream_id_and_is_cleaned() {
        let plain_restore = {
            let structure = StructureBuilder::new()
                .add_field("p".to_string())
                .add_field(1u32)
                .append_field(Value::Value(Box::new(Value::from(5u32))))
                .build()
                .unwrap();
            OwnedValue::try_from(Value::Structure(structure)).unwrap()
        };
        let res = results(
            vec![stream(Some(SOURCE_MONITOR), Some("mon\u{7}itor:\n1"))],
            Some(plain_restore),
            Some(2),
        );
        let Outcome::Granted(Some((grant, _))) = outcome(0, &res, monitor()) else {
            panic!("a grant is expected");
        };
        assert_eq!(grant.target.output, "monitor:1");
        assert_eq!(grant.target.name, "monitor:1");
        assert_eq!(clean_text(&"é".repeat(200), 5), "éé");
    }

    #[test]
    fn a_missing_source_type_falls_back_to_the_single_type_asked() {
        let res = results(
            vec![stream(None, None)],
            Some(restore_value("DP-1")),
            Some(2),
        );
        let window = Asked {
            types: SOURCE_WINDOW,
            multiple: false,
        };
        let Outcome::Granted(Some((grant, _))) = outcome(0, &res, window) else {
            panic!("a grant is expected");
        };
        assert_eq!(grant.target.kind, SOURCE_WINDOW);
        // With several types asked and no type given, nothing is kept.
        let both = Asked {
            types: SOURCE_MONITOR | SOURCE_WINDOW,
            multiple: false,
        };
        assert_eq!(outcome(0, &res, both), Outcome::Granted(None));
    }

    #[test]
    fn nothing_usable_is_a_granted_none() {
        let monitor_stream = || vec![stream(Some(SOURCE_MONITOR), None)];
        let cases: Vec<(&str, HashMap<String, OwnedValue>)> = vec![
            ("no restore data", results(monitor_stream(), None, Some(2))),
            (
                "two streams",
                results(
                    vec![
                        stream(Some(SOURCE_MONITOR), None),
                        stream(Some(SOURCE_MONITOR), None),
                    ],
                    Some(restore_value("a")),
                    Some(2),
                ),
            ),
            (
                "no stream",
                results(vec![], Some(restore_value("a")), Some(2)),
            ),
            (
                "a type outside the question",
                results(
                    vec![stream(Some(SOURCE_WINDOW), None)],
                    Some(restore_value("a")),
                    Some(2),
                ),
            ),
            (
                "an unknown type",
                results(
                    vec![stream(Some(8), None)],
                    Some(restore_value("a")),
                    Some(2),
                ),
            ),
            (
                "a wide type",
                results(
                    vec![stream(Some(3), None)],
                    Some(restore_value("a")),
                    Some(2),
                ),
            ),
        ];
        for (what, res) in cases {
            assert_eq!(
                outcome(0, &res, monitor()),
                Outcome::Granted(None),
                "{what}"
            );
        }
        let mut no_streams = results(monitor_stream(), Some(restore_value("a")), Some(2));
        no_streams.remove("streams");
        assert_eq!(outcome(0, &no_streams, monitor()), Outcome::Granted(None));
        // A malformed question never yields a grant.
        let ok = results(monitor_stream(), Some(restore_value("a")), Some(2));
        assert_eq!(outcome(0, &ok, Asked::INVALID), Outcome::Granted(None));
        assert_eq!(
            outcome(
                0,
                &ok,
                Asked {
                    types: SOURCE_VIRTUAL | 8,
                    multiple: false
                }
            ),
            Outcome::Granted(None)
        );
    }

    #[test]
    fn the_response_code_picks_the_outcome() {
        let res = HashMap::new();
        assert_eq!(outcome(1, &res, monitor()), Outcome::Cancelled);
        assert_eq!(outcome(2, &res, monitor()), Outcome::Refused);
        assert_eq!(outcome(9, &res, monitor()), Outcome::Refused);
        assert_eq!(outcome(0, &res, monitor()), Outcome::Granted(None));
    }

    #[test]
    fn persist_mode_of_the_result_is_carried() {
        for (mode, want) in [
            (Some(0), Persist::Never),
            (Some(1), Persist::Session),
            (Some(2), Persist::Always),
            (None, Persist::Session),
        ] {
            let res = results(
                vec![stream(Some(SOURCE_MONITOR), None)],
                Some(restore_value("a")),
                mode,
            );
            let Outcome::Granted(Some((_, persist))) = outcome(0, &res, monitor()) else {
                panic!("a grant is expected");
            };
            assert_eq!(persist, want, "{mode:?}");
        }
    }
}
