//! The D-Bus side of the data: reading what the portal and the backend send
//! (`SelectSources` options, `Start` results) into the plain types of
//! [`crate::decision`], and building the restore data the backend gets back.
//!
//! The restore data is the backend's own: `(suv)` = provider, version of its
//! format, private payload. The relay holds the payload (for a few seconds, in
//! memory) as the bytes of its D-Bus serialization and only looks inside for
//! the facts a user could read on screen: the output name and the window
//! class, for a region of a screen its rectangle, for a workspace its name,
//! when the payload is a dictionary that has them.

use std::collections::HashMap;

use zbus::zvariant::serialized::{Context, Data};
use zbus::zvariant::{to_bytes, Endian, OwnedValue, StructureBuilder, Value};

use crate::decision::{
    is_one_known_type, source_fits, Asked, Grant, Outcome, Persist, Rect, Restore, Target,
    MAX_PROVIDER_LEN, MAX_RESTORE_DATA, MAX_TARGET_TEXT_LEN, SOURCE_MONITOR, SOURCE_VIRTUAL,
    SOURCE_WINDOW,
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

/// What the app asked in `SelectSources`. An option that is not there is the
/// portal's default (`types` monitors, `multiple` off): an app that says
/// nothing asks for the default. An option that is there with a value of the
/// wrong kind makes the whole question [`Asked::INVALID`]. A `types` of 0, or
/// with bits the portal does not know, is kept as it is and is not valid
/// ([`Asked::is_valid`]): it is not a mask, so it never matches a granted
/// question, and it is not the same as an absent `types`.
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

/// The rectangle under `geometry` in the private payload of a `(suv)` restore
/// value: a structure of four unsigned integers (x, y, width, height). Best
/// effort, like [`payload_text`]; whether it is something to share is for
/// [`Rect::is_valid`].
fn payload_geometry(restore_data: &Value<'_>) -> Option<Rect> {
    let Value::Structure(structure) = plain(restore_data) else {
        return None;
    };
    let Value::Dict(dict) = plain(structure.fields().get(2)?) else {
        return None;
    };
    let (_, value) = dict.iter().find(|(k, _)| as_str(k) == Some("geometry"))?;
    let Value::Structure(geometry) = plain(value) else {
        return None;
    };
    let [x, y, width, height] = geometry.fields() else {
        return None;
    };
    Some(Rect {
        x: as_u32(x)?,
        y: as_u32(y)?,
        width: as_u32(width)?,
        height: as_u32(height)?,
    })
}

/// What a picker needs to find a virtual source again. The backend calls a
/// rectangle of a screen and a workspace by the same type; they differ in the
/// payload: a region has the screen (`output`) and its rectangle
/// (`geometry`), a workspace has its name (`workspace`). Whatever has neither
/// is a target nothing can be found by, and is not kept.
fn virtual_target(restore_data: &Value<'_>) -> Target {
    let clean = |text: Option<String>| clean_text(&text.unwrap_or_default(), MAX_TARGET_TEXT_LEN);
    let output = clean(payload_text(restore_data, "output"));
    let region = payload_geometry(restore_data)
        .filter(|rect| rect.is_valid())
        .filter(|_| !output.is_empty());
    if let Some(rect) = region {
        return Target {
            kind: SOURCE_VIRTUAL,
            name: clean_text(&format!("{output} {}", rect.text()), MAX_TARGET_TEXT_LEN),
            output,
            class: String::new(),
            rect: Some(rect),
        };
    }
    let name = clean(payload_text(restore_data, "workspace"));
    Target {
        kind: SOURCE_VIRTUAL,
        output: String::new(),
        class: String::new(),
        name,
        rect: None,
    }
}

/// What a picker needs to find a source again, from the facts the backend
/// gave: the output name (`output` of the restore payload, else the stream's
/// `mapping_id` or `id` for a monitor) and the window class (`windowClass`);
/// for a virtual source, see [`virtual_target`].
fn target_from(kind: u32, restore_data: &Value<'_>, stream_id: Option<String>) -> Target {
    if kind == SOURCE_VIRTUAL {
        return virtual_target(restore_data);
    }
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
        rect: None,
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
    if !is_one_known_type(target_type) || !source_fits(target_type, asked.types) {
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
    fn an_absent_types_asks_for_monitors_and_a_zero_or_unknown_one_is_not_a_mask() {
        let mut options: HashMap<String, OwnedValue> = HashMap::new();
        // Nothing said about the types, with or without the other options:
        // the portal's default, monitors.
        assert_eq!(asked_from(&options).types, SOURCE_MONITOR);
        assert!(asked_from(&options).is_valid());
        options.insert("multiple".to_string(), OwnedValue::from(true));
        assert_eq!(asked_from(&options).types, SOURCE_MONITOR);
        assert!(asked_from(&options).is_valid());
        // Every mask of known types is itself.
        for types in 1u32..=7 {
            options.insert("types".to_string(), OwnedValue::from(types));
            let asked = asked_from(&options);
            assert_eq!((asked.types, asked.is_valid()), (types, true));
        }
        // A 0, or a mask with a bit the portal does not know, is said and is
        // not a mask: kept as it was, never valid, never an absent `types`.
        for types in [0u32, 8, 9, 16, u32::MAX] {
            options.insert("types".to_string(), OwnedValue::from(types));
            let asked = asked_from(&options);
            assert_eq!((asked.types, asked.is_valid()), (types, false));
        }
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

    /// A restore value the way the backend writes it for a region (`output`
    /// and a `(uuuu)` `geometry`) or a workspace (`workspace`), `extra` being
    /// further keys of the payload.
    fn virtual_restore(extra: &[(&str, Value<'static>)]) -> OwnedValue {
        let mut pairs = vec![
            ("withCursor", Value::from(true)),
            ("timeIssued", Value::from(1_700_000_000u64)),
            ("token", Value::from(42u64)),
        ];
        pairs.extend(extra.iter().cloned());
        let structure = StructureBuilder::new()
            .add_field("hyprland".to_string())
            .add_field(3u32)
            .append_field(Value::Value(Box::new(dict(&pairs))))
            .build()
            .unwrap();
        OwnedValue::try_from(Value::Structure(structure)).unwrap()
    }

    fn geometry(x: u32, y: u32, width: u32, height: u32) -> Value<'static> {
        Value::Structure(
            StructureBuilder::new()
                .add_field(x)
                .add_field(y)
                .add_field(width)
                .add_field(height)
                .build()
                .unwrap(),
        )
    }

    fn virtual_asked(types: u32) -> Asked {
        Asked {
            types,
            multiple: false,
        }
    }

    fn virtual_grant(restore: OwnedValue, asked: Asked) -> Option<Target> {
        let res = results(
            vec![stream(Some(SOURCE_VIRTUAL), None)],
            Some(restore),
            Some(2),
        );
        match outcome(0, &res, asked) {
            Outcome::Granted(Some((grant, _))) => Some(grant.target),
            Outcome::Granted(None) => None,
            other => panic!("a grant or nothing is expected, got {other:?}"),
        }
    }

    #[test]
    fn a_region_grant_carries_its_screen_and_rectangle() {
        let restore = virtual_restore(&[
            ("output", Value::from("DP-2".to_string())),
            ("geometry", geometry(10, 20, 300, 200)),
        ]);
        let target = virtual_grant(restore, virtual_asked(SOURCE_MONITOR)).expect("a grant");
        assert_eq!(target.kind, SOURCE_VIRTUAL);
        assert_eq!(target.output, "DP-2");
        assert_eq!(
            target.rect,
            Some(Rect {
                x: 10,
                y: 20,
                width: 300,
                height: 200
            })
        );
        assert!(target.class.is_empty());
        assert!(target.is_region() && !target.is_workspace());
        assert!(target.identifies());
    }

    #[test]
    fn a_workspace_grant_carries_its_name_and_never_an_id() {
        let restore = virtual_restore(&[("workspace", Value::from("web".to_string()))]);
        let target = virtual_grant(restore, virtual_asked(SOURCE_VIRTUAL)).expect("a grant");
        assert_eq!(target.kind, SOURCE_VIRTUAL);
        assert_eq!(target.name, "web");
        assert!(target.output.is_empty() && target.class.is_empty());
        assert_eq!(target.rect, None);
        assert!(target.is_workspace() && !target.is_region());
        // The restore value is the backend's and is kept as it came.
        let with_id = virtual_restore(&[
            ("workspace", Value::from("web".to_string())),
            ("workspaceId", Value::from(7u32)),
        ]);
        let kept = virtual_grant(with_id, virtual_asked(SOURCE_VIRTUAL)).expect("a grant");
        assert_eq!(kept, target);
    }

    #[test]
    fn a_region_with_a_geometry_that_makes_no_sense_is_not_something_to_find_again() {
        let region = |geometry: Value<'static>| {
            virtual_restore(&[
                ("output", Value::from("DP-2".to_string())),
                ("geometry", geometry),
            ])
        };
        let cases = [
            ("no width", geometry(0, 0, 0, 10)),
            ("no height", geometry(0, 0, 10, 0)),
            ("too wide", geometry(0, 0, 1 << 31, 10)),
            ("too far", geometry(u32::MAX, 0, 10, 10)),
            (
                "not four numbers",
                Value::Structure(
                    StructureBuilder::new()
                        .add_field(1u32)
                        .add_field(2u32)
                        .add_field(3u32)
                        .build()
                        .unwrap(),
                ),
            ),
            (
                "not unsigned",
                Value::Structure(
                    StructureBuilder::new()
                        .add_field(1i32)
                        .add_field(2i32)
                        .add_field(3i32)
                        .add_field(4i32)
                        .build()
                        .unwrap(),
                ),
            ),
            ("not a structure", Value::from(5u32)),
        ];
        for (what, value) in cases {
            let target = virtual_grant(region(value), virtual_asked(SOURCE_MONITOR))
                .expect("the grant is still there for the gesture");
            assert_eq!(target.rect, None, "{what}");
            assert!(!target.is_region() && !target.identifies(), "{what}");
        }
        // A rectangle without a screen to be on is no region either.
        let nameless = virtual_restore(&[("geometry", geometry(1, 2, 3, 4))]);
        let target = virtual_grant(nameless, virtual_asked(SOURCE_MONITOR)).expect("a grant");
        assert!(!target.is_region() && !target.identifies());
    }

    #[test]
    fn a_virtual_source_answers_a_question_for_monitors_or_virtual_sources_only() {
        let restore = || {
            virtual_restore(&[
                ("output", Value::from("DP-2".to_string())),
                ("geometry", geometry(10, 20, 300, 200)),
            ])
        };
        for asked in [
            SOURCE_MONITOR,
            SOURCE_VIRTUAL,
            SOURCE_MONITOR | SOURCE_VIRTUAL,
            SOURCE_MONITOR | SOURCE_WINDOW,
            SOURCE_WINDOW | SOURCE_VIRTUAL,
            SOURCE_MONITOR | SOURCE_WINDOW | SOURCE_VIRTUAL,
        ] {
            assert!(
                virtual_grant(restore(), virtual_asked(asked)).is_some(),
                "{asked}"
            );
        }
        // Windows only, nothing, or a type nobody knows: not a grant.
        for asked in [SOURCE_WINDOW, 0, 8, SOURCE_VIRTUAL | 8] {
            assert!(
                virtual_grant(restore(), virtual_asked(asked)).is_none(),
                "{asked}"
            );
        }
        // A monitor stream does not answer a question for virtual sources.
        let res = results(
            vec![stream(Some(SOURCE_MONITOR), None)],
            Some(restore_value("DP-2")),
            Some(2),
        );
        assert_eq!(
            outcome(0, &res, virtual_asked(SOURCE_VIRTUAL)),
            Outcome::Granted(None)
        );
    }

    #[test]
    fn a_virtual_source_with_neither_a_rectangle_nor_a_name_is_granted_but_not_kept() {
        let target = virtual_grant(virtual_restore(&[]), virtual_asked(SOURCE_VIRTUAL))
            .expect("a grant for the gesture");
        assert_eq!(target.kind, SOURCE_VIRTUAL);
        assert!(!target.is_region() && !target.is_workspace() && !target.identifies());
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
