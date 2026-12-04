//! `--apply-system`: [`crate::render_system`]'s plan, checked
//! against what is on disk and written to `/etc` for every account. The
//! same rules as Settings' system writer (`hyprnux-settings`'
//! `config/desktop_sync.rs` and its root helper `write-files`):
//!
//! - an op goes in only when its target is switched on, explicitly `true`,
//!   in the system tier's `targets` ([`crate::config::system_switches`]);
//! - a file is replaced only when it is missing or Hyprnux wrote it (its
//!   first line is [`MANAGED_HEADER`]); `/etc/dconf/profile/user` is only
//!   ever created, never replaced;
//! - with `enabled` off, every file of [`SYSTEM_PATHS`] that Hyprnux wrote
//!   is deleted, whatever `targets` says;
//! - a link, a file that is not a regular one, or a folder on the way that
//!   is a link, not owned by the expected owner, or writable by group or
//!   others, is never written: it is reported and left as it is.
//!
//! Nothing here elevates: the binary refuses to write unless it runs as
//! root. Every path sits under [`SystemTarget::root`], so tests write under
//! a folder of their own.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

use crate::config::{rooted, SystemSwitches};
use crate::ops::Op;
use crate::render::{dconf_profile_reads_local, MANAGED_HEADER};
use crate::system::{render_system, WriteMode, SYSTEM_PATHS};

/// The dconf keyfile: the file whose write or removal needs `dconf update`.
pub const DCONF_KEYFILE: &str = "/etc/dconf/db/local.d/50-hyprnux";

/// Where the system files go, and who must own the folders on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemTarget {
    /// The folder `/etc` is under: `/` in production.
    pub root: PathBuf,
    /// The uid the folders on the way must belong to: 0 in production.
    pub owner_uid: u32,
}

/// What is done to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileAction {
    /// Written whole, over a missing file or one Hyprnux wrote.
    Replace,
    /// Written only if it is still missing.
    Create,
    /// Deleted: Hyprnux wrote it and the system tier is off.
    Delete,
    /// Left as it is; `reason` says why.
    Skip,
}

/// One file of the plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFile {
    /// The file, under the target's root.
    pub path: PathBuf,
    pub action: FileAction,
    /// What is written, for [`FileAction::Replace`] and
    /// [`FileAction::Create`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Why a file is skipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What `--apply-system` does, or would do with `--dry-run`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemApplyPlan {
    /// The system tier's `enabled`.
    pub enabled: bool,
    pub files: Vec<PlannedFile>,
    /// Whether `dconf update` runs afterwards: the dconf keyfile is
    /// replaced or deleted.
    pub dconf_update: bool,
    /// `/etc/dconf/profile/user` exists without reading the local database
    /// (or cannot be checked): the dconf settings will not apply until an
    /// administrator adds `system-db:local` to it.
    pub profile_warning: bool,
}

/// Whether `op` is wanted by the system tier: its target is exactly `true`
/// in `targets`. An op whose target `targets` does not hold is left out, so
/// a plan writes less, never more.
pub fn system_wants(targets: &Map<String, Value>, op: &Op) -> bool {
    targets.get(op_target(op)) == Some(&Value::Bool(true))
}

fn op_target(op: &Op) -> &str {
    match op {
        Op::Gsettings { target, .. }
        | Op::Ini { target, .. }
        | Op::File { target, .. }
        | Op::Line { target, .. }
        | Op::Hyprctl { target, .. }
        | Op::Signal { target, .. }
        | Op::JsonKey { target, .. }
        | Op::Xrdb { target, .. } => target,
    }
}

/// The plan for `ops` (the generator's, unfiltered) under `switches`,
/// checked against the files under `target`. Reads only.
pub fn plan_system_apply(
    ops: &[Op],
    switches: &SystemSwitches,
    target: &SystemTarget,
) -> SystemApplyPlan {
    if switches.enabled {
        plan_apply(ops, &switches.targets, target)
    } else {
        plan_remove(target)
    }
}

fn plan_apply(ops: &[Op], targets: &Map<String, Value>, target: &SystemTarget) -> SystemApplyPlan {
    let wanted: Vec<Op> = ops
        .iter()
        .filter(|op| system_wants(targets, op))
        .cloned()
        .collect();
    let system = render_system(&wanted);
    let mut plan = SystemApplyPlan {
        enabled: true,
        files: Vec::new(),
        dconf_update: false,
        profile_warning: false,
    };
    for file in system.files {
        let path = rooted(&target.root, file.path);
        let probed = probe(&path, target);
        let (action, reason) = match (file.mode, &probed) {
            (WriteMode::Replace, Probed::Absent) => (FileAction::Replace, None),
            (WriteMode::Replace, Probed::Content(existing)) if owned(existing) => {
                (FileAction::Replace, None)
            }
            (WriteMode::Replace, Probed::Content(_)) => (
                FileAction::Skip,
                Some("it exists and Hyprnux did not write it".to_string()),
            ),
            (WriteMode::CreateIfAbsent, Probed::Absent) => (FileAction::Create, None),
            (WriteMode::CreateIfAbsent, Probed::Content(existing)) => {
                if !dconf_profile_reads_local(existing) {
                    plan.profile_warning = true;
                }
                (
                    FileAction::Skip,
                    Some("it exists and is only ever created".to_string()),
                )
            }
            (mode, Probed::Refused(reason)) => {
                if mode == WriteMode::CreateIfAbsent {
                    plan.profile_warning = true;
                }
                (FileAction::Skip, Some(reason.clone()))
            }
        };
        if action == FileAction::Replace && file.path == DCONF_KEYFILE {
            plan.dconf_update = true;
        }
        let content = matches!(action, FileAction::Replace | FileAction::Create)
            .then(|| file.content.clone());
        plan.files.push(PlannedFile {
            path,
            action,
            content,
            reason,
        });
    }
    plan
}

fn plan_remove(target: &SystemTarget) -> SystemApplyPlan {
    let mut plan = SystemApplyPlan {
        enabled: false,
        files: Vec::new(),
        dconf_update: false,
        profile_warning: false,
    };
    for &literal in SYSTEM_PATHS {
        let path = rooted(&target.root, literal);
        match probe(&path, target) {
            Probed::Content(existing) if owned(&existing) => {
                if literal == DCONF_KEYFILE {
                    plan.dconf_update = true;
                }
                plan.files.push(PlannedFile {
                    path,
                    action: FileAction::Delete,
                    content: None,
                    reason: None,
                });
            }
            // Missing, someone else's, or not safe to touch: never deleted.
            _ => {}
        }
    }
    plan
}

/// Writes `plan` under `target`. Each file is checked again just before it
/// is touched; a file that changed since the plan is left as it is. The
/// files that could not be written, one line each (empty: all done).
/// `dconf update` is the caller's.
pub fn apply_system_plan(plan: &SystemApplyPlan, target: &SystemTarget) -> Vec<String> {
    let mut errors = Vec::new();
    for file in &plan.files {
        let done = match file.action {
            FileAction::Skip => continue,
            FileAction::Replace => match probe(&file.path, target) {
                Probed::Absent => write_file(&file.path, file.content.as_deref(), true),
                Probed::Content(existing) if owned(&existing) => {
                    write_file(&file.path, file.content.as_deref(), true)
                }
                _ => Err(changed()),
            },
            FileAction::Create => match probe(&file.path, target) {
                Probed::Absent => write_file(&file.path, file.content.as_deref(), false),
                _ => Err(changed()),
            },
            FileAction::Delete => match probe(&file.path, target) {
                Probed::Content(existing) if owned(&existing) => fs::remove_file(&file.path),
                _ => Err(changed()),
            },
        };
        if let Err(error) = done {
            errors.push(format!("{}: {error}", file.path.display()));
        }
    }
    errors
}

fn changed() -> io::Error {
    io::Error::other("it changed since the plan was made; left as it is")
}

/// What is at a system path.
enum Probed {
    Absent,
    Content(String),
    /// Not to be touched, for this reason.
    Refused(String),
}

fn probe(path: &Path, target: &SystemTarget) -> Probed {
    if let Some(reason) = unsafe_folder(path, target) {
        return Probed::Refused(reason);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Probed::Refused("it is a symbolic link".into())
        }
        Ok(meta) if !meta.is_file() => return Probed::Refused("it is not a regular file".into()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Probed::Absent,
        Err(error) => return Probed::Refused(format!("it cannot be checked: {error}")),
    }
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Probed::Content(text),
            Err(_) => Probed::Refused("it is not UTF-8 text".into()),
        },
        Err(error) => Probed::Refused(format!("it cannot be read: {error}")),
    }
}

/// Why a folder from the target's root down to `path`'s own folder is not
/// safe to write in: a link, not a folder, not owned by the expected owner,
/// or writable by group or others. A folder that does not exist yet is
/// fine (it is made, by the writer).
fn unsafe_folder(path: &Path, target: &SystemTarget) -> Option<String> {
    let parent = path.parent()?;
    let rest = parent.strip_prefix(&target.root).ok()?;
    let mut folder = target.root.clone();
    let mut folders = vec![folder.clone()];
    for part in rest.components() {
        folder.push(part);
        folders.push(folder.clone());
    }
    for folder in folders {
        let meta = match fs::symlink_metadata(&folder) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => return Some(format!("{} cannot be checked: {error}", folder.display())),
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Some(format!("{} is not a plain folder", folder.display()));
        }
        if meta.uid() != target.owner_uid {
            return Some(format!(
                "{} is not owned by uid {}",
                folder.display(),
                target.owner_uid
            ));
        }
        if meta.mode() & 0o022 != 0 {
            return Some(format!(
                "{} is writable by group or others",
                folder.display()
            ));
        }
    }
    None
}

/// Whether Hyprnux wrote `content`: its first line, one trailing `\r`
/// taken off, is [`MANAGED_HEADER`] (the root helper's own rule).
fn owned(content: &str) -> bool {
    let first = content.split('\n').next().unwrap_or("");
    first.strip_suffix('\r').unwrap_or(first) == MANAGED_HEADER
}

/// Writes `content` to `path`, mode 0644, through a new temporary file in
/// the same folder: renamed over `path` when `replace`, else linked to
/// `path` only if nothing is there yet (an existing file is left alone).
/// Folders on the way are made 0755.
fn write_file(path: &Path, content: Option<&str>, replace: bool) -> io::Result<()> {
    let content = content.unwrap_or_default();
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no file name"));
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(folder)?;
    let temp = folder.join(format!(
        ".{}.hyprnux-{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temp)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if replace {
            fs::rename(&temp, path)
        } else {
            let linked = fs::hard_link(&temp, path);
            let _ = fs::remove_file(&temp);
            match linked {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
                other => other,
            }
        }
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// This process's effective uid, from `/proc/self/status`; `None` when it
/// cannot be read (then the process is not taken for root).
pub fn effective_uid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("Uid:"))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

#[cfg(test)]
#[path = "system_apply_tests.rs"]
mod tests;
