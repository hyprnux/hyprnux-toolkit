//! What may run as root: one copy of the
//! rules, called by Settings when a page loads and again before the
//! administrator is asked, by `--check-manifests`, and by the root helper
//! `run-action` on the declaration it read itself, whatever the route: a
//! page the signature opens and a page an administrator accepted are held
//! to the same rules.
//!
//! The rules are about the declaration and, when the caller has read them,
//! the script's bytes. They never read a file, and they never look at the
//! script's text (the lint, [`crate::lint`], runs off-root only).
//!
//! - an `as: root` action runs one `script` or one system-scope
//!   `systemdUnit` (a root `provider` comes with a later Settings), needs a
//!   `confirm`, and takes no `path` input;
//! - a script runs under an interpreter of the closed list, or is an ELF
//!   (no interpreter, a bound file starting with `\x7fELF`);
//! - no literal `-c` or `-e` in an interpreter script's argv (never asked
//!   of an ELF, whose options are ordinary arguments), and every `text`
//!   input of an ELF has a `pattern`;
//! - every value the administrator's prompt can show (an `enum` or `set`
//!   value, a `const`) is displayable ([`super::argv::is_displayable`]);
//! - a system-scope `systemdUnit` needs `as: root`, in `run` and `after`;
//! - a root action's `after` holds at most [`MAX_AFTER_INDEX`] + 1 steps,
//!   so the helper's `after <i> <code>` line is always one Settings reads.

use serde_json::Value;

use super::argv::is_displayable;
use super::decl::{
    ActionDecl, ArgElement, As, ExecutorDecl, InputKind, ScriptDecl, SystemdUnitDecl, ValueFrom,
};
use super::{interpreter, DEFAULT_TIMEOUT, ELF_MAGIC, MAX_INLINE, MAX_TIMEOUT};
use crate::ids::{is_bound_path, is_written_path, Digest};
use crate::status::{Refusal, MAX_AFTER_INDEX};

/// Why an action may not run as root. The helper reports `refusal` as
/// `refused <word>`; Settings shows `message` (a load error or a refusal
/// before the prompt).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootRuleError {
    /// The status word the helper answers with.
    pub refusal: Refusal,
    /// What is wrong, for a person who writes manifests.
    pub message: String,
}

impl std::fmt::Display for RootRuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RootRuleError {}

fn refuse<T>(refusal: Refusal, message: impl Into<String>) -> Result<T, RootRuleError> {
    Err(RootRuleError {
        refusal,
        message: message.into(),
    })
}

/// The `op` words and the `systemctl` arguments each stands for. `status`
/// is read-only and never root.
pub fn systemd_op_words(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "start" => &["start"],
        "stop" => &["stop"],
        "restart" => &["restart"],
        "try-restart" => &["try-restart"],
        "reload" => &["reload"],
        "enable" => &["enable"],
        "disable" => &["disable"],
        "enable-now" => &["enable", "--now"],
        "disable-now" => &["disable", "--now"],
        _ => return None,
    })
}

/// Whether `op` is one of the systemd operations a root action may name
/// (`status` included).
pub fn is_systemd_op(op: &str) -> bool {
    op == "status" || systemd_op_words(op).is_some()
}

/// A unit name:
/// `^[A-Za-z0-9:_.@-]+\.(service|socket|timer|path|target)$`.
pub fn is_unit_name(unit: &str) -> bool {
    ["service", "socket", "timer", "path", "target"]
        .iter()
        .any(|kind| {
            unit.strip_suffix(kind)
                .and_then(|rest| rest.strip_suffix('.'))
                .is_some_and(|name| {
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b":_.@-".contains(&b))
                })
        })
}

/// A root `systemdUnit`: system scope only (`user` comes with a later
/// Settings), a unit of the grammar, an op that changes something.
pub fn check_root_systemd_unit(unit: &SystemdUnitDecl) -> Result<(), RootRuleError> {
    match unit.scope.as_str() {
        "system" => {}
        "user" => {
            return refuse(
                Refusal::Later,
                "a root systemdUnit is of the system scope (the user scope comes with a later \
                 Settings)",
            )
        }
        other => return refuse(Refusal::Action, format!("systemdUnit scope \"{other}\"")),
    }
    if !is_unit_name(&unit.unit) {
        return refuse(
            Refusal::Action,
            format!("\"{}\" is not a unit name", unit.unit),
        );
    }
    if unit.op == "status" {
        return refuse(
            Refusal::Action,
            "systemdUnit \"status\" only reads, and never runs as root",
        );
    }
    if systemd_op_words(&unit.op).is_none() {
        return refuse(
            Refusal::Action,
            format!("\"{}\" is not a systemdUnit op", unit.op),
        );
    }
    Ok(())
}

/// A system-scope `systemdUnit` in `run` or `after` needs `as: root`, for
/// every action: the account's executor never reaches
/// systemd's own polkit.
pub fn check_systemd_scope(decl: &ActionDecl) -> Result<(), String> {
    let system_unit = |executor: &ExecutorDecl| matches!(executor, ExecutorDecl::SystemdUnit(unit) if unit.scope == "system");
    if decl.as_ != As::Root && decl.run.iter().chain(&decl.after).any(system_unit) {
        return Err("a system-scope \"systemdUnit\" needs \"as\": \"root\"".to_string());
    }
    Ok(())
}

fn displayable_json(value: &Value) -> bool {
    match value {
        Value::String(text) => is_displayable(text),
        Value::Array(items) => items.iter().all(displayable_json),
        _ => true,
    }
}

/// The shape of a root script: one of `path` with its `sha256` or
/// `inline`, within the helper's bounds, and what it binds well-formed.
fn check_script_shape(script: &ScriptDecl) -> Result<(), RootRuleError> {
    match (&script.path, &script.sha256, &script.inline) {
        (Some(path), Some(sha256), None) => {
            if !is_bound_path(path) {
                return refuse(
                    Refusal::Action,
                    format!("script \"path\" \"{path}\" is not a bound path"),
                );
            }
            if Digest::parse(sha256).is_err() {
                return refuse(
                    Refusal::Action,
                    "script \"sha256\" is not a lowercase hex SHA-256",
                );
            }
        }
        (None, None, Some(inline)) => {
            if inline.len() > MAX_INLINE {
                return refuse(
                    Refusal::Action,
                    format!("an inline script holds at most {} KiB", MAX_INLINE >> 10),
                );
            }
        }
        _ => {
            return refuse(
                Refusal::Action,
                "a script is either \"path\" with \"sha256\", or \"inline\"",
            )
        }
    }
    if let Some(timeout) = script.timeout {
        if !(1..=MAX_TIMEOUT).contains(&timeout) {
            return refuse(
                Refusal::Action,
                format!("\"timeout\" is 1 to {MAX_TIMEOUT} seconds"),
            );
        }
    }
    for (path, digest) in &script.companions {
        if !is_bound_path(path) || Digest::parse(digest).is_err() {
            return refuse(
                Refusal::Action,
                format!("companion \"{path}\" is a bound path with its lowercase hex SHA-256"),
            );
        }
    }
    for path in &script.writes {
        if !is_written_path(path) {
            return refuse(
                Refusal::Action,
                format!("\"writes\" \"{path}\" is not a written path"),
            );
        }
    }
    Ok(())
}

/// A literal argument that could turn a bound program into a shell:
/// `-c` or `-e`, or an option cluster starting with either (`-ce`, `-cx`).
/// Asked of an interpreter's script only (security's answer 4, 2026-10-19):
/// the helper builds an interpreter's argv itself, so what follows the
/// script's path is the script's own argument; an ELF's options are
/// ordinary arguments, which its digest covers.
fn is_code_flag(literal: &str) -> bool {
    literal.starts_with("-c") || literal.starts_with("-e")
}

fn check_root_script(
    decl: &ActionDecl,
    script: &ScriptDecl,
    bytes: Option<&[u8]>,
) -> Result<(), RootRuleError> {
    check_script_shape(script)?;
    let is_elf = match script.interpreter.as_deref() {
        Some(name) => {
            if interpreter(name).is_none() {
                return refuse(
                    Refusal::Interpreter,
                    format!(
                        "\"interpreter\" \"{name}\" is not one of {}",
                        super::INTERPRETERS.join(", ")
                    ),
                );
            }
            false
        }
        None => {
            // No interpreter: an ELF program, bound by path. Anything that
            // starts with `#!` would pick its own interpreter (binfmt_script)
            // and escape the closed list.
            if script.path.is_none() {
                return refuse(
                    Refusal::Interpreter,
                    "an inline script names its \"interpreter\"",
                );
            }
            if let Some(bytes) = bytes {
                if !bytes.starts_with(ELF_MAGIC) {
                    return refuse(
                        Refusal::Script,
                        "a script with no \"interpreter\" is an ELF program, and this file is not one",
                    );
                }
            }
            true
        }
    };
    if let Some(literal) =
        script
            .argv
            .iter()
            .filter(|_| !is_elf)
            .find_map(|element| match element {
                ArgElement::Literal(text) if is_code_flag(text) => Some(text),
                _ => None,
            })
    {
        return refuse(
            Refusal::Script,
            format!("a root script never takes the literal argument \"{literal}\""),
        );
    }
    if is_elf {
        if let Some((name, _)) = decl
            .inputs
            .iter()
            .find(|(_, input)| input.kind == InputKind::Text && input.pattern.is_none())
        {
            return refuse(
                Refusal::Script,
                format!("input \"{name}\" of a root ELF program needs a \"pattern\""),
            );
        }
    }
    if let Some(stdin) = &script.stdin {
        if !decl.inputs.contains_key(stdin) {
            return refuse(
                Refusal::Action,
                format!("\"stdin\" names \"{stdin}\", which is not an input"),
            );
        }
    }
    Ok(())
}

/// The rules of an `as: root` action: everything above that
/// the declaration shows, and the script's first bytes when the caller has
/// them (`script`: the bound file's, read the bounded way).
///
/// The `Refusal` of the error is the helper's answer. Rules that depend on
/// Settings' own tables (providers, control references, deep links) are
/// not here: they decide nothing about what runs as root.
///
/// Precondition: every input of `decl` passed
/// [`check_decl`](super::inputs::check_decl), which refuses a malformed
/// `from` (the helper's `admit::check_actions_shape` runs it first). A
/// `from` that does not read is not looked at again here.
pub fn check_root_action(decl: &ActionDecl, script: Option<&[u8]>) -> Result<(), RootRuleError> {
    if decl.as_ != As::Root {
        return refuse(Refusal::Action, "the action does not run as root");
    }
    let Some(run) = &decl.run else {
        return refuse(Refusal::Action, "a root action needs a \"run\" executor");
    };
    if decl.uses.is_some() {
        return refuse(
            Refusal::Later,
            "\"uses\" runs another app's action, which comes with a later Settings",
        );
    }
    if decl.confirm.is_none() {
        return refuse(Refusal::Action, "a root action needs a \"confirm\"");
    }
    if decl
        .inputs
        .values()
        .any(|input| input.kind == InputKind::Path)
    {
        return refuse(
            Refusal::Action,
            "a \"path\" input is never passed to a root action",
        );
    }
    for (name, input) in &decl.inputs {
        let mut shown = input.values.iter().flatten().map(String::as_str);
        if shown.any(|value| !is_displayable(value)) {
            return refuse(
                Refusal::Action,
                format!(
                    "a value of input \"{name}\" holds a control, format or separator character"
                ),
            );
        }
        if let Ok(ValueFrom::Const(constant)) = input.from.read() {
            if !displayable_json(&constant) {
                return refuse(
                    Refusal::Action,
                    format!("the constant of input \"{name}\" holds a control, format or separator character"),
                );
            }
        }
    }
    match run {
        ExecutorDecl::Script(script_decl) => check_root_script(decl, script_decl, script)?,
        ExecutorDecl::SystemdUnit(unit) => check_root_systemd_unit(unit)?,
        ExecutorDecl::Provider(_) => {
            return refuse(
                Refusal::Later,
                "a root \"provider\" comes with a later Settings (root@1)",
            )
        }
        other => {
            return refuse(
                Refusal::Action,
                format!(
                    "\"as\": \"root\" runs a script or a systemdUnit, not {}",
                    other.kind().name()
                ),
            )
        }
    }
    // `after`: the systemd units first (the helper runs those, in order);
    // then the compositor and shell steps, which Settings runs once the
    // helper reports success.
    if decl.after.len() > MAX_AFTER_INDEX + 1 {
        return refuse(
            Refusal::Action,
            format!(
                "a root action's \"after\" holds at most {} steps",
                MAX_AFTER_INDEX + 1
            ),
        );
    }
    let mut settings_steps = false;
    for step in &decl.after {
        match step {
            ExecutorDecl::SystemdUnit(unit) => {
                if settings_steps {
                    return refuse(
                        Refusal::Action,
                        "in \"after\", the systemdUnit steps come before the others",
                    );
                }
                check_root_systemd_unit(unit)?;
            }
            ExecutorDecl::Compositor(_) | ExecutorDecl::ShellIpc(_) => settings_steps = true,
            other => {
                return refuse(
                    Refusal::Action,
                    format!(
                        "\"after\" runs systemdUnit, compositor or shellIpc executors, not {}",
                        other.kind().name()
                    ),
                )
            }
        }
    }
    Ok(())
}

/// The seconds a root script may run: its `timeout`, or the default.
pub fn root_timeout(script: &ScriptDecl) -> u64 {
    script.timeout.unwrap_or(DEFAULT_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SHA: &str = "a675b1ef5382b0046eedb35ebfefbca391bbed2414604aff33956b70d6bfa75d";

    fn confirm() -> Value {
        json!({"title": "t", "body": "b", "confirmLabel": "ok"})
    }

    fn root(run: Value) -> ActionDecl {
        action(json!({"label": "x", "as": "root", "run": run, "confirm": confirm()}))
    }

    fn action(value: Value) -> ActionDecl {
        serde_json::from_value(value).unwrap()
    }

    fn sh_path() -> Value {
        json!({"kind": "script", "path": "a.sh", "sha256": SHA, "interpreter": "/usr/bin/sh"})
    }

    fn elf() -> Value {
        json!({"kind": "script", "path": "bin/tool", "sha256": SHA})
    }

    fn refusal(result: Result<(), RootRuleError>) -> Refusal {
        result.unwrap_err().refusal
    }

    #[test]
    fn the_shapes_that_run_as_root() {
        for run in [
            sh_path(),
            json!({"kind": "script", "inline": "true", "interpreter": "/usr/bin/bash"}),
            json!({"kind": "script", "path": "a.py", "sha256": SHA, "interpreter": "/usr/bin/python3",
                   "argv": ["--go", "{n}"], "timeout": 600, "writes": ["/etc/x.conf", "~/.config/y"],
                   "companions": {"bin/helper": SHA}}),
            json!({"kind": "systemdUnit", "scope": "system", "unit": "avahi-daemon.service", "op": "restart"}),
            json!({"kind": "systemdUnit", "scope": "system", "unit": "a.timer", "op": "enable-now"}),
        ] {
            let decl = root(run.clone());
            assert_eq!(check_root_action(&decl, None), Ok(()), "{run}");
        }
        // An ELF, with the bytes that say so.
        let decl = root(elf());
        assert_eq!(check_root_action(&decl, None), Ok(()));
        assert_eq!(check_root_action(&decl, Some(b"\x7fELF\x02\x01")), Ok(()));
    }

    #[test]
    fn what_is_not_a_root_action() {
        // Not root, no run, no confirm, a path input, other kinds.
        let user = action(json!({"label": "x", "run": sh_path(), "confirm": confirm()}));
        assert_eq!(refusal(check_root_action(&user, None)), Refusal::Action);
        let no_run = action(json!({"label": "x", "as": "root", "confirm": confirm()}));
        assert_eq!(refusal(check_root_action(&no_run, None)), Refusal::Action);
        let no_confirm = action(json!({"label": "x", "as": "root", "run": sh_path()}));
        assert_eq!(
            refusal(check_root_action(&no_confirm, None)),
            Refusal::Action
        );
        let path_input = action(
            json!({"label": "x", "as": "root", "run": sh_path(), "confirm": confirm(),
            "inputs": {"where": {"type": "path", "from": {"key": "k"}}}}),
        );
        assert_eq!(
            refusal(check_root_action(&path_input, None)),
            Refusal::Action
        );
        for kind in [
            json!({"kind": "program", "exec": "/usr/bin/true"}),
            json!({"kind": "dbus", "bus": "system", "dest": "a.b", "path": "/a", "interface": "a.b", "member": "M"}),
            json!({"kind": "compositor", "op": "reload"}),
            json!({"kind": "shellIpc", "target": "a", "verb": "b"}),
            json!({"kind": "requestFile", "path": "~/a", "template": {}}),
        ] {
            assert_eq!(
                refusal(check_root_action(&root(kind.clone()), None)),
                Refusal::Action,
                "{kind}"
            );
        }
        let provider =
            root(json!({"kind": "provider", "provider": "json", "target": "/etc/x", "edits": []}));
        assert_eq!(refusal(check_root_action(&provider, None)), Refusal::Later);
        let uses = action(
            json!({"label": "x", "as": "root", "uses": "a.b:c@1", "confirm": confirm(), "run": sh_path()}),
        );
        assert_eq!(refusal(check_root_action(&uses, None)), Refusal::Later);
    }

    #[test]
    fn the_interpreter_list_is_closed_and_an_elf_is_an_elf() {
        for interpreter in [
            "/usr/bin/perl",
            "/bin/sh",
            "sh",
            "/usr/bin/env",
            "/usr/bin/sh ",
            "/usr/bin/zsh",
        ] {
            let decl = root(
                json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": interpreter}),
            );
            assert_eq!(
                refusal(check_root_action(&decl, None)),
                Refusal::Interpreter,
                "{interpreter}"
            );
        }
        // No interpreter and an inline body: nothing to run.
        let inline = root(json!({"kind": "script", "inline": "true"}));
        assert_eq!(
            refusal(check_root_action(&inline, None)),
            Refusal::Interpreter
        );
        // An "ELF" that is a `#!` script, a shell script, an empty file, a
        // truncated magic.
        let decl = root(elf());
        for bytes in [
            b"#!/usr/bin/perl\nprint 1\n".as_slice(),
            b"#!/bin/sh\ntrue\n",
            b"",
            b"\x7fEL",
            b" \x7fELF",
            b"ELF",
        ] {
            assert_eq!(
                refusal(check_root_action(&decl, Some(bytes))),
                Refusal::Script,
                "{bytes:?}"
            );
        }
        // The magic is only asked of a script with no interpreter.
        let with = root(sh_path());
        assert_eq!(check_root_action(&with, Some(b"#!/bin/sh\ntrue\n")), Ok(()));
    }

    #[test]
    fn a_literal_code_flag_is_refused_for_an_interpreter_never_for_an_elf() {
        for flag in ["-c", "-e", "-ce", "-cx", "-eu", "-exec"] {
            let mut run = sh_path();
            run["argv"] = json!(["--ok", flag]);
            let decl = root(run);
            assert_eq!(
                refusal(check_root_action(&decl, None)),
                Refusal::Script,
                "{flag}"
            );
            // An ELF's options are ordinary arguments (security, 2026-10-19).
            let mut run = elf();
            run["argv"] = json!(["--ok", flag]);
            assert_eq!(check_root_action(&root(run), None), Ok(()), "{flag}");
        }
        for fine in ["--config", "-x", "c", "e", "--eval", "avahi-on", "{n}", "-"] {
            let mut run = sh_path();
            run["argv"] = json!([fine]);
            assert_eq!(check_root_action(&root(run), None), Ok(()), "{fine}");
        }
    }

    #[test]
    fn every_text_input_of_an_elf_has_a_pattern() {
        let with = |pattern: Option<&str>| {
            let mut input = json!({"type": "text", "maxLength": 9, "from": {"key": "k"}});
            if let Some(pattern) = pattern {
                input["pattern"] = json!(pattern);
            }
            action(
                json!({"label": "x", "as": "root", "run": elf(), "confirm": confirm(),
                "inputs": {"name": input}}),
            )
        };
        assert_eq!(
            refusal(check_root_action(&with(None), None)),
            Refusal::Script
        );
        assert_eq!(check_root_action(&with(Some("[a-z]+")), None), Ok(()));
        // A script under an interpreter does not need one.
        let sh = action(
            json!({"label": "x", "as": "root", "run": sh_path(), "confirm": confirm(),
            "inputs": {"name": {"type": "text", "maxLength": 9, "from": {"key": "k"}}}}),
        );
        assert_eq!(check_root_action(&sh, None), Ok(()));
        // Other kinds of input are not text.
        let other = action(
            json!({"label": "x", "as": "root", "run": elf(), "confirm": confirm(),
            "inputs": {"flag": {"type": "bool", "from": {"key": "k"}},
                       "pick": {"type": "enum", "values": ["a"], "from": {"key": "k"}}}}),
        );
        assert_eq!(check_root_action(&other, None), Ok(()));
    }

    #[test]
    fn what_the_prompt_shows_is_displayable() {
        let with = |input: Value| {
            action(
                json!({"label": "x", "as": "root", "run": sh_path(), "confirm": confirm(),
                "inputs": {"v": input}}),
            )
        };
        for bad in ["a\u{202e}b", "a\u{200b}b", "a\nb", "a\u{feff}", "\u{2028}"] {
            let enum_input =
                with(json!({"type": "enum", "values": ["ok", bad], "from": {"key": "k"}}));
            assert_eq!(
                refusal(check_root_action(&enum_input, None)),
                Refusal::Action,
                "{bad:?}"
            );
            let set_input = with(json!({"type": "set", "values": [bad], "from": {"key": "k"}}));
            assert_eq!(
                refusal(check_root_action(&set_input, None)),
                Refusal::Action,
                "{bad:?}"
            );
            let constant = with(json!({"type": "text", "maxLength": 9, "from": {"const": bad}}));
            assert_eq!(
                refusal(check_root_action(&constant, None)),
                Refusal::Action,
                "{bad:?}"
            );
            let list_const =
                with(json!({"type": "set", "values": ["a"], "from": {"const": ["a", bad]}}));
            assert_eq!(
                refusal(check_root_action(&list_const, None)),
                Refusal::Action,
                "{bad:?}"
            );
        }
        let ok = with(
            json!({"type": "enum", "values": ["héllo", "日本語", "a b"], "from": {"const": "a b"}}),
        );
        assert_eq!(check_root_action(&ok, None), Ok(()));
        // A user action keeps J-B's rule: the check is for root only.
        let user = action(json!({"label": "x", "run": sh_path(),
            "inputs": {"v": {"type": "enum", "values": ["a\u{200c}b"], "from": {"key": "k"}}}}));
        assert!(user.as_ != As::Root);
    }

    #[test]
    fn the_script_shape_is_held_as_root_too() {
        for run in [
            json!({"kind": "script", "path": "a", "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "sha256": SHA, "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "inline": "x", "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "path": "../a", "sha256": SHA, "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "path": "/abs", "sha256": "ABC", "interpreter": "/usr/bin/sh"}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "timeout": 0}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "timeout": 601}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "companions": {"../x": SHA}}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "companions": {"x": "short"}}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "writes": ["relative"]}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "writes": ["/"]}),
            json!({"kind": "script", "path": "a", "sha256": SHA, "interpreter": "/usr/bin/sh", "stdin": "nobody"}),
            json!({"kind": "script", "inline": "x".repeat(MAX_INLINE + 1), "interpreter": "/usr/bin/sh"}),
        ] {
            assert_eq!(
                refusal(check_root_action(&root(run.clone()), None)),
                Refusal::Action,
                "{run}"
            );
        }
        let at_cap = json!({"kind": "script", "inline": "x".repeat(MAX_INLINE), "interpreter": "/usr/bin/sh"});
        assert_eq!(check_root_action(&root(at_cap), None), Ok(()));
        assert_eq!(
            root_timeout(&match root(sh_path()).run.unwrap() {
                ExecutorDecl::Script(script) => script,
                _ => unreachable!(),
            }),
            DEFAULT_TIMEOUT
        );
    }

    #[test]
    fn systemd_units_as_root() {
        let unit = |scope: &str, name: &str, op: &str| {
            root(json!({"kind": "systemdUnit", "scope": scope, "unit": name, "op": op}))
        };
        for op in [
            "start",
            "stop",
            "restart",
            "try-restart",
            "reload",
            "enable",
            "disable",
            "enable-now",
            "disable-now",
        ] {
            assert_eq!(
                check_root_action(&unit("system", "a.service", op), None),
                Ok(()),
                "{op}"
            );
        }
        assert_eq!(
            refusal(check_root_action(
                &unit("system", "a.service", "status"),
                None
            )),
            Refusal::Action
        );
        assert_eq!(
            refusal(check_root_action(
                &unit("system", "a.service", "kill"),
                None
            )),
            Refusal::Action
        );
        assert_eq!(
            refusal(check_root_action(&unit("user", "a.service", "start"), None)),
            Refusal::Later
        );
        assert_eq!(
            refusal(check_root_action(
                &unit("global", "a.service", "start"),
                None
            )),
            Refusal::Action
        );
        for bad in [
            "a",
            "a.mount",
            ".service",
            "a b.service",
            "a/b.service",
            "-x.service",
            "a.service\n",
            "a.service.service ",
            "../a.service",
        ] {
            let result = check_root_action(&unit("system", bad, "start"), None);
            // `-x.service` is a valid unit name (systemctl is
            // called with `--` before it); the others are not.
            if bad == "-x.service" {
                assert_eq!(result, Ok(()));
            } else {
                assert_eq!(refusal(result), Refusal::Action, "{bad:?}");
            }
        }
        for ok in [
            "a.service",
            "avahi-daemon.service",
            "getty@tty1.service",
            "a:b_c.d@e.target",
            "x.socket",
            "x.timer",
            "x.path",
        ] {
            assert!(is_unit_name(ok), "{ok}");
        }
        assert_eq!(
            systemd_op_words("enable-now"),
            Some(&["enable", "--now"][..])
        );
        assert_eq!(systemd_op_words("status"), None);
        assert!(is_systemd_op("status"));
        assert!(!is_systemd_op("mask"));
    }

    #[test]
    fn after_steps_run_systemd_first() {
        let with_after = |after: Value| {
            action(
                json!({"label": "x", "as": "root", "run": sh_path(), "confirm": confirm(), "after": after}),
            )
        };
        let unit =
            json!({"kind": "systemdUnit", "scope": "system", "unit": "a.service", "op": "restart"});
        let shell = json!({"kind": "shellIpc", "target": "bar", "verb": "reload"});
        let comp = json!({"kind": "compositor", "op": "reload"});
        assert_eq!(
            check_root_action(&with_after(json!([unit, unit, comp, shell])), None),
            Ok(())
        );
        assert_eq!(check_root_action(&with_after(json!([comp])), None), Ok(()));
        assert_eq!(
            refusal(check_root_action(&with_after(json!([comp, unit])), None)),
            Refusal::Action
        );
        assert_eq!(
            refusal(check_root_action(&with_after(json!([shell, unit])), None)),
            Refusal::Action
        );
        let user_unit =
            json!({"kind": "systemdUnit", "scope": "user", "unit": "a.service", "op": "restart"});
        assert_eq!(
            refusal(check_root_action(&with_after(json!([user_unit])), None)),
            Refusal::Later
        );
        let status =
            json!({"kind": "systemdUnit", "scope": "system", "unit": "a.service", "op": "status"});
        assert_eq!(
            refusal(check_root_action(&with_after(json!([status])), None)),
            Refusal::Action
        );
        let program = json!({"kind": "program", "exec": "/usr/bin/true"});
        assert_eq!(
            refusal(check_root_action(&with_after(json!([program])), None)),
            Refusal::Action
        );
    }

    #[test]
    fn after_holds_no_more_steps_than_a_status_line_can_name() {
        let with_after = |steps: usize| {
            let unit = json!({"kind": "systemdUnit", "scope": "system", "unit": "a.service", "op": "restart"});
            action(json!({
                "label": "x", "as": "root", "run": sh_path(), "confirm": confirm(),
                "after": vec![unit; steps],
            }))
        };
        assert_eq!(
            check_root_action(&with_after(MAX_AFTER_INDEX + 1), None),
            Ok(())
        );
        let last = crate::status::Status::After {
            index: MAX_AFTER_INDEX,
            code: 1,
        };
        assert_eq!(crate::status::Status::parse(&last.line()), Ok(last));
        assert_eq!(
            refusal(check_root_action(&with_after(MAX_AFTER_INDEX + 2), None)),
            Refusal::Action
        );
    }

    #[test]
    fn a_system_scope_unit_needs_root_in_run_and_after() {
        let unit =
            json!({"kind": "systemdUnit", "scope": "system", "unit": "a.service", "op": "restart"});
        let user_unit =
            json!({"kind": "systemdUnit", "scope": "user", "unit": "a.service", "op": "restart"});
        let as_user_run = action(json!({"label": "x", "run": unit}));
        assert!(check_systemd_scope(&as_user_run).is_err());
        let as_user_after = action(
            json!({"label": "x", "run": {"kind": "compositor", "op": "reload"}, "after": [unit]}),
        );
        assert!(check_systemd_scope(&as_user_after).is_err());
        // User scope is not this rule's business; root actions pass it.
        assert!(check_systemd_scope(&action(json!({"label": "x", "run": user_unit}))).is_ok());
        assert!(check_systemd_scope(&root(unit)).is_ok());
        assert!(check_systemd_scope(&action(json!({"label": "x", "run": sh_path()}))).is_ok());
    }
}
