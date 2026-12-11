//! The one file the relay writes: what a user picked last time with
//! "remember" on, one preference per app.
//!
//! `$XDG_STATE_HOME/hyprnux/screencast-relay.json`, written 0600 in a folder
//! created 0700, replaced atomically (a temporary file next to it, synced,
//! then renamed over it). Only this process's own user may own the folder or
//! the file, and neither may be reachable by another user: otherwise the file
//! is not read and not written. The file is versioned, bounded (entries, size
//! of each field, size of the whole), and read tolerantly: anything unreadable
//! means nothing is remembered, never an error for the caller.
//!
//! It holds, per app: the app id, the type of the chosen target, its output
//! name and window class, a readable name and the date; for a region of a
//! screen also its rectangle (`target_rect`, an optional key that only a
//! region has), and for a workspace its name (never its id, which lasts one
//! picker request). No restore data, no token, no image, no window content:
//! nothing in it lets anyone obtain a capture, it only tells a picker what to
//! preselect.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{json, Map, Value};

use crate::decision::{
    bound, Preference, Rect, Target, MAX_APP_ID_LEN, MAX_PREFERENCES, MAX_TARGET_TEXT_LEN,
};
use crate::wire::clean_text;

pub const FILE_NAME: &str = "screencast-relay.json";
/// The small file that says the one-time purge of the stored restore tokens
/// is done, next to the preferences.
pub const PURGE_MARKER: &str = "screencast-tokens-purged";
/// Version 2: preferences only. (Version 1 held restore data and is never
/// read: a file of that version means nothing is remembered, and the next
/// write replaces it.)
pub const FORMAT_VERSION: u64 = 2;
/// A bigger file is not read: it is not ours. (64 entries of a few hundred
/// bytes each stay well under it.)
pub const MAX_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `$XDG_STATE_HOME/hyprnux`, or `None` when no state folder is known.
    pub fn default_location() -> Option<Self> {
        hyprnux_appearance::xdg::state_home().map(|state| Self::new(state.join("hyprnux")))
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    /// What the file remembers. Nothing at all when it is absent, unreadable,
    /// too big, of another version, damaged, or not private to this user;
    /// the reason is logged except for plain absence.
    pub fn load(&self) -> Vec<Preference> {
        match self.read() {
            Ok(Some(bytes)) => decode(&bytes),
            Ok(None) => Vec::new(),
            Err(why) => {
                eprintln!(
                    "xdg-desktop-portal-hyprnux-screencast: not reading {}: {why}",
                    self.path().display()
                );
                Vec::new()
            }
        }
    }

    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::symlink_metadata(&self.dir) {
            Ok(meta) => check_dir(&meta)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.path())
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        check_file(&meta)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid("the file is too big"));
        }
        Ok(Some(bytes))
    }

    /// Replace the file with `entries`: the whole file or nothing, 0600.
    pub fn save(&self, entries: &[Preference]) -> io::Result<()> {
        self.ensure_dir()?;
        let bytes = encode(entries);
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid("the entries do not fit the size bound"));
        }
        self.replace(FILE_NAME, &bytes)
    }

    /// The marker that says the one-time purge of the stored restore tokens
    /// is done (see [`crate::purge`]).
    pub fn purge_marker(&self) -> PathBuf {
        self.dir.join(PURGE_MARKER)
    }

    /// Whether the purge marker is there: a regular file of this user's, in a
    /// folder that is ours, that no other user can reach. Anything else (a
    /// link, a file others could have written, an unreadable folder) means the
    /// purge is not known to be done.
    pub fn purge_done(&self) -> bool {
        let dir_ok = fs::symlink_metadata(&self.dir)
            .map(|meta| check_dir(&meta).is_ok())
            .unwrap_or(false);
        dir_ok
            && fs::symlink_metadata(self.purge_marker())
                .map(|meta| check_file(&meta).is_ok())
                .unwrap_or(false)
    }

    /// Write the purge marker: 0600, in the state folder (created 0700 when
    /// missing), the whole file or nothing.
    pub fn mark_purged(&self) -> io::Result<()> {
        self.ensure_dir()?;
        self.replace(PURGE_MARKER, b"done\n")
    }

    /// The file `name` of the folder, replaced with `bytes`: a temporary file
    /// next to it, synced, then renamed over it.
    fn replace(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let tmp = self.dir.join(format!(
            ".{name}.{}.{}.tmp",
            std::process::id(),
            NEXT_TMP.fetch_add(1, Ordering::Relaxed)
        ));
        let result =
            write_private(&tmp, bytes).and_then(|()| fs::rename(&tmp, self.dir.join(name)));
        match result {
            Ok(()) => {
                // Best effort: make the rename itself durable.
                if let Ok(dir) = File::open(&self.dir) {
                    let _ = dir.sync_all();
                }
                Ok(())
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    /// The folder, created 0700 when missing; refused when it is not ours or
    /// another user could write in it.
    fn ensure_dir(&self) -> io::Result<()> {
        match fs::symlink_metadata(&self.dir) {
            Ok(meta) => check_dir(&meta),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(&self.dir)?;
                check_dir(&fs::symlink_metadata(&self.dir)?)
            }
            Err(e) => Err(e),
        }
    }
}

static NEXT_TMP: AtomicU32 = AtomicU32::new(0);

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

fn denied(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, what.to_string())
}

fn euid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// A real folder (not a link), ours, that no other user can write in.
fn check_dir(meta: &fs::Metadata) -> io::Result<()> {
    if !meta.is_dir() {
        return Err(denied("the state folder is not a plain folder"));
    }
    if meta.uid() != euid() {
        return Err(denied("the state folder belongs to another user"));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(denied("the state folder is writable by others"));
    }
    Ok(())
}

/// A regular file, ours, that no other user can read or write.
fn check_file(meta: &fs::Metadata) -> io::Result<()> {
    if !meta.is_file() {
        return Err(denied("not a regular file"));
    }
    if meta.uid() != euid() {
        return Err(denied("the file belongs to another user"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(denied("the file is reachable by others"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(invalid("the file is too big"));
    }
    Ok(())
}

/// A new file at `path`, mode 0600, never through a link, with `bytes`
/// written and synced. A stale file of that name (a crashed run's) is
/// removed once.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let open = || {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
    };
    let mut file = match open() {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            fs::remove_file(path)?;
            open()?
        }
        other => other?,
    };
    file.write_all(bytes)?;
    file.sync_all()
}

/// The file's text for `entries`.
pub fn encode(entries: &[Preference]) -> Vec<u8> {
    let list: Vec<Value> = entries
        .iter()
        .map(|e| {
            let mut entry = json!({
                "app_id": e.app_id,
                "target_type": e.target.kind,
                "target_output": e.target.output,
                "target_class": e.target.class,
                "target_name": e.target.name,
                "saved_at": e.saved_at,
            });
            // Only a region has one; every other entry keeps the keys it
            // always had, so a file with no region is the file it was.
            if let (Some(rect), Some(map)) = (e.target.rect, entry.as_object_mut()) {
                map.insert(
                    "target_rect".to_string(),
                    json!([rect.x, rect.y, rect.width, rect.height]),
                );
            }
            entry
        })
        .collect();
    let mut bytes = serde_json::to_vec_pretty(&json!({
        "version": FORMAT_VERSION,
        "entries": list,
    }))
    .unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// What `bytes` remembers: every entry that is well formed, bounded, at most
/// one per app. Anything else is dropped, the whole file when it is not a
/// version-2 document.
pub fn decode(bytes: &[u8]) -> Vec<Preference> {
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    if root.get("version").and_then(Value::as_u64) != Some(FORMAT_VERSION) {
        return Vec::new();
    }
    let Some(Value::Array(list)) = root.get("entries") else {
        return Vec::new();
    };
    bound(
        list.iter()
            .take(MAX_PREFERENCES * 4)
            .filter_map(entry_from_json)
            .collect(),
    )
}

fn entry_from_json(value: &Value) -> Option<Preference> {
    let entry: &Map<String, Value> = value.as_object()?;
    // Written clean; a hand-edited text is cleaned again, a long one dropped.
    let text = |key: &str| -> Option<String> {
        let s = entry.get(key)?.as_str()?;
        (s.len() <= MAX_TARGET_TEXT_LEN).then(|| clean_text(s, MAX_TARGET_TEXT_LEN))
    };
    let app_id = entry.get("app_id")?.as_str()?;
    if app_id.len() > MAX_APP_ID_LEN {
        return None;
    }
    Some(Preference {
        app_id: app_id.to_string(),
        target: Target {
            kind: u32::try_from(entry.get("target_type")?.as_u64()?).ok()?,
            output: text("target_output")?,
            class: text("target_class")?,
            name: text("target_name")?,
            rect: rect_from_json(entry.get("target_rect"))?,
        },
        saved_at: entry.get("saved_at")?.as_u64()?,
    })
}

/// The optional `target_rect` of an entry: absent is no rectangle (the outer
/// `Some`), four unsigned numbers are one, and anything else makes the whole
/// entry unreadable (the outer `None`): a region read without its rectangle
/// would preselect something the user did not pick.
fn rect_from_json(value: Option<&Value>) -> Option<Option<Rect>> {
    let Some(value) = value else {
        return Some(None);
    };
    let numbers = value.as_array()?;
    let [x, y, width, height] = numbers.as_slice() else {
        return None;
    };
    let number = |n: &Value| n.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Some(Rect {
        x: number(x)?,
        y: number(y)?,
        width: number(width)?,
        height: number(height)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::{SOURCE_MONITOR, SOURCE_VIRTUAL, SOURCE_WINDOW};
    use hyprnux_appearance::testing::ScratchDir;
    use std::os::unix::fs::PermissionsExt;

    fn entry(app: &str, saved_at: u64) -> Preference {
        Preference {
            app_id: app.to_string(),
            target: Target {
                kind: SOURCE_MONITOR,
                output: "DP-2".to_string(),
                class: String::new(),
                name: "DP-2".to_string(),
                rect: None,
            },
            saved_at,
        }
    }

    fn window_entry(app: &str, saved_at: u64) -> Preference {
        Preference {
            app_id: app.to_string(),
            target: Target {
                kind: SOURCE_WINDOW,
                output: String::new(),
                class: "firefox".to_string(),
                name: "firefox".to_string(),
                rect: None,
            },
            saved_at,
        }
    }

    fn region_entry(app: &str, saved_at: u64) -> Preference {
        Preference {
            app_id: app.to_string(),
            target: Target {
                kind: SOURCE_VIRTUAL,
                output: "DP-2".to_string(),
                class: String::new(),
                name: "DP-2 10,20,300,200".to_string(),
                rect: Some(Rect {
                    x: 10,
                    y: 20,
                    width: 300,
                    height: 200,
                }),
            },
            saved_at,
        }
    }

    fn workspace_entry(app: &str, saved_at: u64) -> Preference {
        Preference {
            app_id: app.to_string(),
            target: Target {
                kind: SOURCE_VIRTUAL,
                output: String::new(),
                class: String::new(),
                name: "web".to_string(),
                rect: None,
            },
            saved_at,
        }
    }

    /// The entry of a region as a JSON value, `rect` being its rectangle.
    fn json_region(app: &str, rect: Value) -> Value {
        json!({"app_id": app, "target_type": 4, "target_output": "DP-2",
               "target_class": "", "target_name": "DP-2 10,20,300,200",
               "target_rect": rect, "saved_at": 1})
    }

    /// An entry of the file, as a JSON value, for the tolerant-reading tests.
    fn json_entry(app: &str) -> Value {
        json!({"app_id": app, "target_type": 1, "target_output": "DP-2",
               "target_class": "", "target_name": "DP-2", "saved_at": 1})
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
    }

    fn fresh(label: &str) -> (ScratchDir, Store) {
        let scratch = ScratchDir::new(label);
        let store = Store::new(scratch.path().join("state").join("hyprnux"));
        (scratch, store)
    }

    /// A store whose folder exists with the right rights.
    fn existing(label: &str) -> (ScratchDir, Store) {
        let (scratch, store) = fresh(label);
        store.ensure_dir().unwrap();
        (scratch, store)
    }

    // -- format --

    #[test]
    fn the_format_is_stable() {
        // A version-2 file as written today must keep reading.
        let text = r#"{
          "version": 2,
          "entries": [{
            "app_id": "org.example.Recorder",
            "target_type": 1,
            "target_output": "DP-2",
            "target_class": "",
            "target_name": "DP-2",
            "saved_at": 1765324800
          }]
        }"#;
        assert_eq!(
            decode(text.as_bytes()),
            vec![entry("org.example.Recorder", 1_765_324_800)]
        );
    }

    #[test]
    fn encode_then_decode_is_the_identity_and_is_pretty_json() {
        let entries = vec![entry("b.b", 5), window_entry("a.a", 9)];
        let bytes = encode(&entries);
        assert!(bytes.ends_with(b"\n"));
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["version"], 2);
        let mut back = decode(&bytes);
        back.sort_by_key(|e| e.saved_at);
        assert_eq!(back, vec![entry("b.b", 5), window_entry("a.a", 9)]);
        // Nothing but a preference is in there: no restore data, no token,
        // no image data.
        let keys: std::collections::BTreeSet<_> = json["entries"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        let expected: std::collections::BTreeSet<_> = [
            "app_id",
            "target_type",
            "target_output",
            "target_class",
            "target_name",
            "saved_at",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(keys, expected);
    }

    #[test]
    fn a_file_written_before_regions_and_workspaces_is_read_in_full() {
        // Exactly what the version that had neither wrote, for a monitor and
        // a window, with the same version number: both are read, with no
        // rectangle, and nothing needs migrating.
        let text = r#"{
          "version": 2,
          "entries": [
            {
              "app_id": "org.example.Recorder",
              "target_type": 1,
              "target_output": "DP-2",
              "target_class": "",
              "target_name": "DP-2",
              "saved_at": 1765324800
            },
            {
              "app_id": "org.example.Call",
              "target_type": 2,
              "target_output": "",
              "target_class": "firefox",
              "target_name": "firefox",
              "saved_at": 1765324700
            }
          ]
        }"#;
        assert_eq!(
            decode(text.as_bytes()),
            vec![
                entry("org.example.Recorder", 1_765_324_800),
                window_entry("org.example.Call", 1_765_324_700),
            ]
        );
        assert_eq!(FORMAT_VERSION, 2);
    }

    #[test]
    fn a_region_keeps_its_rectangle_and_a_workspace_its_name() {
        let entries = vec![
            region_entry("r.r", 3),
            workspace_entry("w.w", 2),
            entry("m.m", 1),
        ];
        let bytes = encode(&entries);
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["version"], 2);
        let by_app = |app: &str| {
            json["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["app_id"] == app)
                .unwrap()
                .clone()
        };
        // The one new key is the region's, and a number each way.
        assert_eq!(by_app("r.r")["target_rect"], json!([10, 20, 300, 200]));
        assert_eq!(by_app("r.r")["target_type"], 4);
        // A workspace is its name, with nothing of an id, and every other
        // entry is written as it always was.
        let workspace = by_app("w.w");
        assert_eq!(workspace["target_name"], "web");
        assert_eq!(workspace["target_output"], "");
        assert!(workspace.get("target_rect").is_none());
        assert!(by_app("m.m").get("target_rect").is_none());
        let mut back = decode(&bytes);
        back.sort_by_key(|e| std::cmp::Reverse(e.saved_at));
        assert_eq!(back, entries);
    }

    #[test]
    fn a_region_without_a_readable_rectangle_is_dropped_with_nothing_else() {
        let mut no_rect = json_region("no.r", json!(null));
        no_rect.as_object_mut().unwrap().remove("target_rect");
        let doc = json!({"version": 2, "entries": [
            json_entry("ok.one"),
            json_region("good.r", json!([10, 20, 300, 200])),
            // Missing, wrong shape, wrong numbers, empty or too big.
            no_rect,
            json_region("null.r", json!(null)),
            json_region("str.r", json!("10,20,300,200")),
            json_region("three.r", json!([10, 20, 300])),
            json_region("five.r", json!([10, 20, 300, 200, 1])),
            json_region("neg.r", json!([-1, 20, 300, 200])),
            json_region("float.r", json!([10.5, 20, 300, 200])),
            json_region("text.r", json!([10, "20", 300, 200])),
            json_region("zero.r", json!([10, 20, 0, 200])),
            json_region("big.r", json!([10, 20, 3_000_000_000u64, 200])),
            json_region("huge.r", json!([10, 20, u64::MAX, 200])),
            // A rectangle on a monitor is not a thing.
            {
                let mut monitor = json_entry("mon.r");
                monitor["target_rect"] = json!([10, 20, 300, 200]);
                monitor
            },
        ]});
        let mut apps: Vec<String> = decode(doc.to_string().as_bytes())
            .into_iter()
            .map(|e| e.app_id)
            .collect();
        apps.sort();
        assert_eq!(apps, vec!["good.r", "ok.one"]);
    }

    #[test]
    fn a_virtual_entry_is_a_region_or_a_workspace_or_nothing() {
        let workspace = |app: &str, output: &str, name: &str| {
            json!({"app_id": app, "target_type": 4, "target_output": output,
                   "target_class": "", "target_name": name, "saved_at": 1})
        };
        let doc = json!({"version": 2, "entries": [
            workspace("web.w", "", "web"),
            // What a relay that knew no rectangle could have written for a
            // region: a screen and no rectangle. It cannot be found again.
            workspace("old.r", "DP-2", "DP-2"),
            // A workspace has no screen of its own; and no name, no entry.
            workspace("on.w", "DP-2", "web"),
            workspace("none.w", "", ""),
        ]});
        let apps: Vec<String> = decode(doc.to_string().as_bytes())
            .into_iter()
            .map(|e| e.app_id)
            .collect();
        assert_eq!(apps, vec!["web.w"]);
    }

    #[test]
    fn a_version_1_file_with_restore_data_is_not_read() {
        let text = r#"{
          "version": 1,
          "entries": [{
            "app_id": "org.example.Recorder",
            "asked_types": 3,
            "asked_multiple": false,
            "target_type": 1,
            "target_name": "DP-2",
            "saved_at": 1765324800,
            "provider": "hyprland",
            "provider_version": 3,
            "data": "0001abff"
          }]
        }"#;
        assert!(decode(text.as_bytes()).is_empty());
    }

    // -- tolerant reading --

    #[test]
    fn garbage_means_nothing_is_remembered() {
        for bytes in [
            &b""[..],
            b"not json",
            b"{",
            b"[]",
            b"null",
            b"{\"version\":3,\"entries\":[]}",
            b"{\"version\":\"2\",\"entries\":[]}",
            b"{\"version\":2}",
            b"{\"version\":2,\"entries\":{}}",
            b"\xff\xfe\x00garbage",
        ] {
            assert!(decode(bytes).is_empty(), "{bytes:?}");
        }
    }

    #[test]
    fn bad_entries_are_dropped_and_good_ones_kept() {
        let with = |app: &str, key: &str, value: Value| {
            let mut entry = json_entry(app);
            entry[key] = value;
            entry
        };
        let mut no_date = json_entry("n.d");
        no_date.as_object_mut().unwrap().remove("saved_at");
        let doc = json!({"version": 2, "entries": [
            json_entry("ok.one"), 3, "x", null,
            with("w.t", "target_type", json!("1")),
            with("b.t", "target_type", json!(3)),
            with("h.t", "target_type", json!(u64::MAX)),
            with("n.o", "target_output", json!(7)),
            no_date,
            // Nothing a picker could find again.
            with("n.i", "target_output", json!("")),
            json_entry("../evil"), json_entry(""), json_entry("ok.two")]});
        let mut apps: Vec<String> = decode(doc.to_string().as_bytes())
            .into_iter()
            .map(|e| e.app_id)
            .collect();
        apps.sort();
        assert_eq!(apps, vec!["ok.one", "ok.two"]);
    }

    #[test]
    fn a_hand_edited_text_is_cleaned_and_a_long_one_dropped() {
        let doc = |name: &str| {
            let mut entry = json_entry("a.b");
            entry["target_name"] = json!(name);
            json!({"version": 2, "entries": [entry]}).to_string()
        };
        assert_eq!(decode(doc("DP\u{7}-1").as_bytes())[0].target.name, "DP-1");
        assert!(decode(doc(&"n".repeat(MAX_TARGET_TEXT_LEN + 1)).as_bytes()).is_empty());
    }

    #[test]
    fn the_entry_count_is_bounded_on_read() {
        let entries: Vec<Value> = (0..(MAX_PREFERENCES * 3))
            .map(|i| {
                let mut entry = json_entry(&format!("app.n{i}"));
                entry["saved_at"] = json!(i);
                entry
            })
            .collect();
        let read = decode(
            json!({"version": 2, "entries": entries})
                .to_string()
                .as_bytes(),
        );
        assert!(read.len() <= MAX_PREFERENCES);
        assert!(!read.is_empty());
    }

    #[test]
    fn extra_keys_in_the_file_are_not_kept() {
        // A hand-added restore payload (or anything else) is ignored: the
        // entry reads back as a plain preference, nothing more.
        let mut with_data = json_entry("a.b");
        with_data["data"] = json!("0001abff");
        with_data["provider"] = json!("hyprland");
        let doc = json!({"version": 2, "entries": [with_data]});
        assert_eq!(decode(doc.to_string().as_bytes()), vec![entry("a.b", 1)]);
    }

    // -- the file on disk --

    #[test]
    fn save_creates_a_private_folder_and_file_and_load_reads_it_back() {
        let (_scratch, store) = fresh("store-save");
        assert!(store.load().is_empty(), "absent folder: nothing");
        store.save(&[entry("a.a", 1), entry("b.b", 2)]).unwrap();
        assert_eq!(mode(&store.dir), 0o700);
        assert_eq!(mode(&store.path()), 0o600);
        let mut back = store.load();
        back.sort_by_key(|e| e.saved_at);
        assert_eq!(back, vec![entry("a.a", 1), entry("b.b", 2)]);
    }

    #[test]
    fn save_leaves_no_temporary_file_and_replaces_in_place() {
        let (_scratch, store) = existing("store-atomic");
        store.save(&[entry("a.a", 1)]).unwrap();
        store.save(&[entry("c.c", 3)]).unwrap();
        let names: Vec<String> = fs::read_dir(&store.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
        assert_eq!(store.load(), vec![entry("c.c", 3)]);
        assert_eq!(mode(&store.path()), 0o600);
    }

    #[test]
    fn a_failed_save_keeps_the_previous_file_and_leaves_no_temporary() {
        let (_scratch, store) = existing("store-failed");
        store.save(&[entry("a.a", 1)]).unwrap();
        // The folder loses its write bit: the temporary file cannot be made.
        fs::set_permissions(&store.dir, fs::Permissions::from_mode(0o500)).unwrap();
        let failed = store.save(&[entry("b.b", 2)]);
        fs::set_permissions(&store.dir, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(failed.is_err());
        assert_eq!(store.load(), vec![entry("a.a", 1)]);
        let names: Vec<_> = fs::read_dir(&store.dir).unwrap().collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn a_stale_temporary_of_the_same_name_does_not_block_the_write() {
        let (_scratch, store) = existing("store-stale");
        let stale = store.dir.join(".stale.tmp");
        fs::write(&stale, b"leftover").unwrap();
        write_private(&stale, b"fresh").unwrap();
        assert_eq!(fs::read(&stale).unwrap(), b"fresh");
        assert_eq!(mode(&stale), 0o600);
        // A link left under that name is replaced, never written through.
        let target = store.dir.join("target");
        fs::write(&target, b"untouched").unwrap();
        let link = store.dir.join(".link.tmp");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        write_private(&link, b"fresh").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
        assert_eq!(fs::read(&link).unwrap(), b"fresh");
    }

    #[test]
    fn a_corrupt_file_reads_as_nothing_and_is_replaced_by_the_next_save() {
        let (_scratch, store) = existing("store-corrupt");
        write_private(&store.path(), b"{ this is not json").unwrap();
        assert!(store.load().is_empty());
        store.save(&[entry("a.a", 1)]).unwrap();
        assert_eq!(store.load(), vec![entry("a.a", 1)]);
    }

    #[test]
    fn a_file_reachable_by_others_is_not_read() {
        let (_scratch, store) = existing("store-open-file");
        store.save(&[entry("a.a", 1)]).unwrap();
        for open in [0o640, 0o644, 0o604, 0o666] {
            fs::set_permissions(store.path(), fs::Permissions::from_mode(open)).unwrap();
            assert!(store.load().is_empty(), "{open:o}");
        }
        fs::set_permissions(store.path(), fs::Permissions::from_mode(0o400)).unwrap();
        assert_eq!(store.load().len(), 1, "owner-only read stays fine");
    }

    #[test]
    fn a_folder_others_can_write_in_is_neither_read_nor_written() {
        let (_scratch, store) = existing("store-open-dir");
        store.save(&[entry("a.a", 1)]).unwrap();
        for open in [0o770, 0o707, 0o777, 0o722] {
            fs::set_permissions(&store.dir, fs::Permissions::from_mode(open)).unwrap();
            assert!(store.load().is_empty(), "{open:o}");
            assert!(store.save(&[entry("b.b", 2)]).is_err(), "{open:o}");
        }
        // Readable by others but not writable (the usual 0755) is accepted.
        fs::set_permissions(&store.dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(store.load().len(), 1);
    }

    #[test]
    fn a_linked_file_or_folder_is_refused() {
        let (scratch, store) = existing("store-links");
        let elsewhere = scratch.path().join("elsewhere.json");
        fs::write(&elsewhere, encode(&[entry("evil.app", 1)])).unwrap();
        fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&elsewhere, store.path()).unwrap();
        assert!(store.load().is_empty(), "a symlinked file is not followed");
        // A save replaces the link itself, not what it points to.
        store.save(&[entry("a.a", 1)]).unwrap();
        assert_eq!(store.load(), vec![entry("a.a", 1)]);
        assert!(fs::read_to_string(&elsewhere).unwrap().contains("evil.app"));

        let linked = scratch.path().join("linked");
        std::os::unix::fs::symlink(&store.dir, &linked).unwrap();
        let through_link = Store::new(linked);
        assert!(through_link.load().is_empty());
        assert!(through_link.save(&[entry("x.x", 1)]).is_err());
    }

    #[test]
    fn a_file_over_the_size_bound_is_not_read() {
        let (_scratch, store) = existing("store-big");
        let mut big = encode(&[entry("a.a", 1)]);
        big.resize(MAX_FILE_BYTES as usize + 1, b' ');
        write_private(&store.path(), &big).unwrap();
        assert!(store.load().is_empty());
    }

    #[test]
    fn something_that_is_not_a_file_is_not_read() {
        let (_scratch, store) = existing("store-dir-as-file");
        fs::create_dir(store.path()).unwrap();
        assert!(store.load().is_empty());
        assert!(store.save(&[entry("a.a", 1)]).is_err());
    }

    #[test]
    fn a_save_that_would_not_fit_is_refused_whole() {
        let (_scratch, store) = existing("store-too-many");
        store.save(&[entry("a.a", 1)]).unwrap();
        let mut huge = entry("big.one", 2);
        huge.target.name = "n".repeat(MAX_FILE_BYTES as usize);
        assert!(store.save(&[huge]).is_err());
        assert_eq!(store.load(), vec![entry("a.a", 1)]);
    }

    #[test]
    fn the_purge_marker_is_a_private_file_next_to_the_preferences() {
        let (_scratch, store) = fresh("store-marker");
        assert!(!store.purge_done(), "no folder, no marker");
        store.mark_purged().unwrap();
        assert!(store.purge_done());
        assert_eq!(mode(&store.dir), 0o700);
        assert_eq!(mode(&store.purge_marker()), 0o600);
        // Writing it again is harmless, and it leaves no temporary file.
        store.mark_purged().unwrap();
        assert!(store.purge_done());
        let mut names: Vec<String> = fs::read_dir(&store.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec![PURGE_MARKER.to_string()]);
        // It does not touch the preferences, nor they it.
        store.save(&[entry("a.a", 1)]).unwrap();
        assert!(store.purge_done());
        assert_eq!(store.load(), vec![entry("a.a", 1)]);
    }

    #[test]
    fn a_marker_that_is_not_ours_alone_does_not_count() {
        let (scratch, store) = existing("store-marker-odd");
        assert!(!store.purge_done(), "a folder without a marker");
        // A marker others could have written is not trusted.
        store.mark_purged().unwrap();
        fs::set_permissions(store.purge_marker(), fs::Permissions::from_mode(0o666)).unwrap();
        assert!(!store.purge_done());
        // Nor a link, whatever it points to, nor a folder of that name.
        fs::remove_file(store.purge_marker()).unwrap();
        let target = scratch.path().join("elsewhere");
        fs::write(&target, b"done\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&target, store.purge_marker()).unwrap();
        assert!(!store.purge_done());
        fs::remove_file(store.purge_marker()).unwrap();
        fs::create_dir(store.purge_marker()).unwrap();
        assert!(!store.purge_done());
        // A folder others can write in does not vouch for a marker in it.
        fs::remove_dir(store.purge_marker()).unwrap();
        store.mark_purged().unwrap();
        assert!(store.purge_done());
        fs::set_permissions(&store.dir, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(!store.purge_done());
        assert!(store.mark_purged().is_err());
    }
}
