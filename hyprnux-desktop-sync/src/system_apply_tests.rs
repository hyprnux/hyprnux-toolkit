//! The system plan checked against a scratch root of each test's own, and
//! written there: never the real `/etc`.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use hyprnux_appearance::testing::ScratchDir;
use serde_json::{json, Map, Value};

use super::*;
use crate::config::{defaults, SystemSwitches};
use crate::ops::generate;
use crate::render::dconf_profile;

/// A scratch root `0755`, owned by this test's own uid (the owner the
/// folder checks expect here, as root is in production).
struct Root {
    _dir: ScratchDir,
    target: SystemTarget,
}

impl Root {
    fn new() -> Self {
        let dir = ScratchDir::new("desktop-sync-system");
        let root = dir.path().join("root");
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        let owner_uid = fs::metadata(&root).unwrap().uid();
        Self {
            _dir: dir,
            target: SystemTarget { root, owner_uid },
        }
    }

    fn at(&self, literal: &str) -> PathBuf {
        rooted(&self.target.root, literal)
    }

    fn put(&self, literal: &str, text: &str) {
        let path = self.at(literal);
        let mut folder = self.target.root.clone();
        for part in path
            .parent()
            .unwrap()
            .strip_prefix(&self.target.root)
            .unwrap()
        {
            folder.push(part);
            if !folder.exists() {
                fs::create_dir(&folder).unwrap();
                fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        fs::write(path, text).unwrap();
    }

    fn read(&self, literal: &str) -> Option<String> {
        fs::read_to_string(self.at(literal)).ok()
    }
}

fn targets() -> Map<String, Value> {
    defaults()["targets"].as_object().unwrap().clone()
}

fn switches(enabled: bool, targets: Map<String, Value>) -> SystemSwitches {
    SystemSwitches {
        enabled,
        targets,
        errors: Vec::new(),
    }
}

fn ops() -> Vec<Op> {
    generate(&json!({}), Some(true))
}

fn actions(plan: &SystemApplyPlan) -> Vec<(String, FileAction)> {
    plan.files
        .iter()
        .map(|file| {
            (
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                file.action,
            )
        })
        .collect()
}

const GTK3: &str = "/etc/gtk-3.0/settings.ini";
const GTK4: &str = "/etc/gtk-4.0/settings.ini";
const PROFILE: &str = "/etc/dconf/profile/user";

#[test]
fn an_empty_root_gets_all_four_files() {
    let root = Root::new();
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    assert_eq!(
        actions(&plan),
        [
            ("settings.ini".into(), FileAction::Replace),
            ("settings.ini".into(), FileAction::Replace),
            ("50-hyprnux".into(), FileAction::Replace),
            ("user".into(), FileAction::Create),
        ]
    );
    assert!(plan.dconf_update);
    assert!(!plan.profile_warning);
    assert!(
        plan.files
            .iter()
            .all(|file| file.path.starts_with(&root.target.root)),
        "every path is under the root"
    );
    assert_eq!(root.read(GTK3), None, "planning writes nothing");

    assert!(apply_system_plan(&plan, &root.target).is_empty());
    for (literal, file) in [GTK3, GTK4, DCONF_KEYFILE, PROFILE].iter().zip(&plan.files) {
        let written = root.read(literal).expect("written");
        assert_eq!(Some(&written), file.content.as_ref());
        assert!(written.starts_with(MANAGED_HEADER));
        let mode = fs::metadata(root.at(literal)).unwrap().mode() & 0o777;
        assert_eq!(mode, 0o644, "{literal}");
    }
    assert_eq!(root.read(PROFILE).unwrap(), dconf_profile());
    let left: Vec<_> = fs::read_dir(root.at("/etc/gtk-3.0"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["settings.ini"], "no temporary file is left");
}

#[test]
fn a_target_not_switched_on_is_left_out() {
    let root = Root::new();
    let all_on = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    let keyfile = |plan: &SystemApplyPlan| {
        plan.files
            .iter()
            .find(|file| file.path.ends_with("50-hyprnux"))
            .and_then(|file| file.content.clone())
            .unwrap()
    };
    assert!(keyfile(&all_on).contains("icon-theme"));

    let mut off = targets();
    off.insert("icons".into(), json!(false));
    off.remove("cursor");
    let plan = plan_system_apply(&ops(), &switches(true, off), &root.target);
    assert!(!keyfile(&plan).contains("icon-theme"));
    assert!(!keyfile(&plan).contains("cursor-theme"));

    let none = plan_system_apply(&ops(), &switches(true, Map::new()), &root.target);
    assert!(none.files.is_empty(), "no switch on: nothing is written");
    assert!(!none.dconf_update);
}

#[test]
fn a_file_hyprnux_did_not_write_is_never_replaced() {
    let root = Root::new();
    root.put(GTK3, "[Settings]\ngtk-theme-name=Mine\n");
    root.put(GTK4, &format!("{MANAGED_HEADER}\nold\n"));
    root.put(PROFILE, "user-db:user\n");
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    assert_eq!(
        actions(&plan),
        [
            ("settings.ini".into(), FileAction::Skip),
            ("settings.ini".into(), FileAction::Replace),
            ("50-hyprnux".into(), FileAction::Replace),
            ("user".into(), FileAction::Skip),
        ]
    );
    assert!(plan.profile_warning, "the profile does not read local");
    assert!(apply_system_plan(&plan, &root.target).is_empty());
    assert_eq!(
        root.read(GTK3).unwrap(),
        "[Settings]\ngtk-theme-name=Mine\n"
    );
    assert_ne!(root.read(GTK4).unwrap(), format!("{MANAGED_HEADER}\nold\n"));
    assert_eq!(root.read(PROFILE).unwrap(), "user-db:user\n");
}

#[test]
fn a_profile_that_reads_local_gives_no_warning() {
    let root = Root::new();
    root.put(PROFILE, "user-db:user\nsystem-db:local\n");
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    assert!(!plan.profile_warning);
    assert_eq!(plan.files[3].action, FileAction::Skip);
}

#[test]
fn off_deletes_only_what_hyprnux_wrote() {
    let root = Root::new();
    root.put(GTK3, &format!("{MANAGED_HEADER}\n[Settings]\n"));
    root.put(GTK4, "[Settings]\nmine=1\n");
    root.put(DCONF_KEYFILE, &format!("{MANAGED_HEADER}\r\n[x]\n"));
    let plan = plan_system_apply(&ops(), &switches(false, targets()), &root.target);
    assert!(!plan.enabled);
    assert_eq!(
        actions(&plan),
        [
            ("settings.ini".into(), FileAction::Delete),
            ("50-hyprnux".into(), FileAction::Delete),
        ]
    );
    assert!(plan.dconf_update);
    assert!(apply_system_plan(&plan, &root.target).is_empty());
    assert_eq!(root.read(GTK3), None);
    assert_eq!(root.read(DCONF_KEYFILE), None);
    assert_eq!(root.read(GTK4).unwrap(), "[Settings]\nmine=1\n");

    let empty = Root::new();
    let plan = plan_system_apply(&ops(), &switches(false, targets()), &empty.target);
    assert!(plan.files.is_empty());
    assert!(!plan.dconf_update);
}

#[test]
fn a_link_or_an_unsafe_folder_is_never_written() {
    let root = Root::new();
    let elsewhere = root.target.root.join("elsewhere");
    fs::write(&elsewhere, format!("{MANAGED_HEADER}\n")).unwrap();
    root.put(GTK4, "");
    fs::remove_file(root.at(GTK4)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, root.at(GTK4)).unwrap();
    root.put(GTK3, &format!("{MANAGED_HEADER}\n"));
    fs::set_permissions(root.at("/etc/gtk-3.0"), fs::Permissions::from_mode(0o777)).unwrap();

    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    let reason = |at: usize| plan.files[at].reason.clone().unwrap_or_default();
    assert_eq!(plan.files[0].action, FileAction::Skip);
    assert!(
        reason(0).contains("writable by group or others"),
        "{}",
        reason(0)
    );
    assert_eq!(plan.files[1].action, FileAction::Skip);
    assert!(reason(1).contains("symbolic link"), "{}", reason(1));
    assert!(apply_system_plan(&plan, &root.target).is_empty());
    assert_eq!(
        fs::read_to_string(&elsewhere).unwrap(),
        format!("{MANAGED_HEADER}\n")
    );
    assert_eq!(root.read(GTK3).unwrap(), format!("{MANAGED_HEADER}\n"));
}

#[test]
fn a_folder_of_another_owner_is_refused() {
    let root = Root::new();
    let other = SystemTarget {
        root: root.target.root.clone(),
        owner_uid: root.target.owner_uid.wrapping_add(1),
    };
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &other);
    assert!(plan
        .files
        .iter()
        .all(|file| file.action == FileAction::Skip));
    assert!(!plan.dconf_update);
}

#[test]
fn a_file_that_changed_since_the_plan_is_left_as_it_is() {
    let root = Root::new();
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    root.put(GTK3, "[Settings]\nmine\n");
    root.put(PROFILE, "mine\n");
    let errors = apply_system_plan(&plan, &root.target);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors
        .iter()
        .all(|error| error.contains("changed since the plan")));
    assert_eq!(root.read(GTK3).unwrap(), "[Settings]\nmine\n");
    assert_eq!(root.read(PROFILE).unwrap(), "mine\n", "never replaced");
    assert!(root.read(GTK4).is_some());
}

#[test]
fn the_plan_serializes_camel_case() {
    let root = Root::new();
    let plan = plan_system_apply(&ops(), &switches(true, targets()), &root.target);
    let value = serde_json::to_value(&plan).unwrap();
    assert_eq!(value["dconfUpdate"], true);
    assert_eq!(value["profileWarning"], false);
    assert_eq!(value["files"][3]["action"], "create");
    assert!(value["files"][0].get("reason").is_none());
}

#[test]
fn the_effective_uid_is_this_process_s() {
    let dir = ScratchDir::new("desktop-sync-uid");
    let path: &Path = dir.path();
    assert_eq!(effective_uid(), Some(fs::metadata(path).unwrap().uid()));
}
