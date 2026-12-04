//! The command line of the root helper `run-action`: one grammar, written
//! by the app before it asks for the administrator's password and parsed
//! by the helper, so what `pkexec` shows is what runs.
//!
//! ```text
//! <verified|unverified> v1 <app> <pageId> <actionId> <digest16> [<input>=<value> …]
//! accept-page           v1 <app> <entry> [<entry> …]
//! pin-page              v1 <app> <entry> [<entry> …]
//! forget-page           v1 <app>
//! ```
//!
//! The words here are those after `argv[0]` (the helper checks its own
//! `argv[0]` and `/proc/self/exe`). The vector table is
//! `tests/vectors/actions/argv.psv`; the app, the helper and the QA
//! stand-in all run it.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::RangeInclusive;

use super::decl::{ActionId, ExecutorDecl, InputName};
use crate::documents::RevocationReason;
use crate::ids::{
    is_action_id, is_app_key, is_entry_page_id, is_reserved_key, is_run_page_id, Digest,
};
use crate::status::Refusal;
use crate::verify::Outcome;

/// The protocol word after the verb: `argv[2]`.
pub const VERSION: &str = "v1";

/// The most arguments a command line carries after `argv[0]`.
pub const MAX_ARGS: usize = 80;

/// The longest argument, in bytes: a `text` input's longest value (4096
/// characters would not fit, so this is the bound the helper enforces)
/// plus its name.
pub const MAX_ARG_BYTES: usize = 4160;

/// The most bytes in all the arguments.
pub const MAX_TOTAL_BYTES: usize = 128 * 1024;

/// The most entries of `accept-page` and `pin-page`.
pub const MAX_ENTRIES: usize = 32;

/// The polkit action of `accept-page`.
pub const ACCEPT_PAGE_ACTION: &str = "org.hyprnux.settings.accept-page";
/// The polkit action of `pin-page`.
pub const PIN_PAGE_ACTION: &str = "org.hyprnux.settings.pin-page";
/// The polkit action of `forget-page`.
pub const FORGET_PAGE_ACTION: &str = "org.hyprnux.settings.forget-page";

/// Whether the page is open to root by its signature (`Verified`) or by an
/// administrator's pin (`Unverified`): the `argv1` of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    /// `verified-hyprnux` or `verified-delegated`, root items not suspended.
    Verified,
    /// A page accepted for this computer: a pin of its exact digest.
    Unverified,
}

impl Route {
    /// The word on the command line.
    pub fn argv1(self) -> &'static str {
        match self {
            Route::Verified => "verified",
            Route::Unverified => "unverified",
        }
    }

    /// The route a word names.
    pub fn from_argv1(word: &str) -> Option<Self> {
        match word {
            "verified" => Some(Route::Verified),
            "unverified" => Some(Route::Unverified),
            _ => None,
        }
    }

    /// The polkit action `pkexec` asks about for this route.
    pub fn polkit_action(self) -> &'static str {
        match self {
            Route::Verified => "org.hyprnux.settings.run-verified",
            Route::Unverified => "org.hyprnux.settings.run-unverified",
        }
    }
}

/// A verification outcome, as far as the route goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutcomeClass {
    /// `verified-hyprnux` or `verified-delegated`.
    Verified,
    /// `expired-root-only`: verified, its root items suspended.
    ExpiredRootOnly,
    /// `unverified`.
    Unverified,
    /// `invalid`.
    Invalid,
    /// `revoked`.
    Revoked,
}

impl From<&Outcome> for OutcomeClass {
    fn from(outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Verified(_) => Self::Verified,
            Outcome::ExpiredRootOnly { .. } => Self::ExpiredRootOnly,
            Outcome::Unverified(_) => Self::Unverified,
            Outcome::Invalid(_) => Self::Invalid,
            Outcome::Revoked(_) => Self::Revoked,
        }
    }
}

/// The route a root action takes, the one rule the app and the
/// helper share. `Verified` wins when both could hold. `Unverified` is for
/// a page that is not open to root by its signature (not verified, or its
/// root items suspended) and has a pin that counts: `pinned` is true when
/// the pin's digest equals the page's recomputed digest and, for a revoked
/// page, the pin records that very revocation. `None` means the page
/// has no root route.
pub fn route(outcome: OutcomeClass, pinned: bool) -> Option<Route> {
    match outcome {
        OutcomeClass::Verified => Some(Route::Verified),
        _ if pinned => Some(Route::Unverified),
        _ => None,
    }
}

/// Why a command line is not the helper's grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgvError {
    /// More than [`MAX_ARGS`] arguments.
    TooManyArgs,
    /// An argument over [`MAX_ARG_BYTES`], or more than
    /// [`MAX_TOTAL_BYTES`] in all.
    TooBig,
    /// An argument holds a character the prompt cannot show faithfully
    /// ([`is_displayable`]).
    NotDisplayable,
    /// No argument, an unknown verb, or a protocol word other than `v1`.
    Verb,
    /// The wrong number of arguments for the verb.
    Shape,
    /// Not an app id (or a `folder:<name>` key where one is allowed).
    App(String),
    /// Not a page id (or a built-in one under another app).
    Page(String),
    /// Not an action id.
    Action(String),
    /// Not 16 lowercase hexadecimal characters.
    Digest(String),
    /// An input that is not `name=value` with a valid name.
    Input(String),
    /// Input names that do not strictly increase in byte order.
    Order(String),
    /// A malformed `<pageId>:<digest16>[:revoked-<reason>]` entry.
    Entry(String),
    /// The same page twice in one verb.
    DuplicateEntry(String),
    /// A reserved app (one of Hyprnux's own) where it may not be accepted
    /// or pinned.
    Reserved(String),
}

impl ArgvError {
    /// The refusal word the helper reports for this error.
    pub fn refusal(&self) -> Refusal {
        match self {
            ArgvError::Reserved(_) => Refusal::Reserved,
            _ => Refusal::Argv,
        }
    }
}

impl fmt::Display for ArgvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArgvError::TooManyArgs => f.write_str("too many arguments"),
            ArgvError::TooBig => f.write_str("an argument or the whole line is too big"),
            ArgvError::NotDisplayable => {
                f.write_str("an argument holds a control, format or separator character")
            }
            ArgvError::Verb => f.write_str("not a verb of the helper, or not protocol v1"),
            ArgvError::Shape => f.write_str("the wrong number of arguments for the verb"),
            ArgvError::App(what) => write!(f, "{what:?} is not an app"),
            ArgvError::Page(what) => write!(f, "{what:?} is not a page id"),
            ArgvError::Action(what) => write!(f, "{what:?} is not an action id"),
            ArgvError::Digest(what) => write!(f, "{what:?} is not a 16 character digest"),
            ArgvError::Input(what) => write!(f, "{what:?} is not a name=value input"),
            ArgvError::Order(what) => {
                write!(
                    f,
                    "input {what:?} is out of order or repeated (names ascend)"
                )
            }
            ArgvError::Entry(what) => write!(f, "{what:?} is not a page entry"),
            ArgvError::DuplicateEntry(what) => write!(f, "page {what:?} is given twice"),
            ArgvError::Reserved(what) => write!(f, "{what:?} is reserved for Hyprnux"),
        }
    }
}

impl std::error::Error for ArgvError {}

/// Unicode's format characters, general category Cf (Unicode 16.0), as
/// sorted ranges: invisible, they reorder text (U+202E), hide breaks
/// (U+200B) or tag it, so a string can show something other than what it
/// holds. The one table of the verifier and of Settings.
pub const FORMAT_CHARS: [RangeInclusive<char>; 21] = [
    '\u{AD}'..='\u{AD}',
    '\u{600}'..='\u{605}',
    '\u{61C}'..='\u{61C}',
    '\u{6DD}'..='\u{6DD}',
    '\u{70F}'..='\u{70F}',
    '\u{890}'..='\u{891}',
    '\u{8E2}'..='\u{8E2}',
    '\u{180E}'..='\u{180E}',
    '\u{200B}'..='\u{200F}',
    '\u{202A}'..='\u{202E}',
    '\u{2060}'..='\u{2064}',
    '\u{2066}'..='\u{206F}',
    '\u{FEFF}'..='\u{FEFF}',
    '\u{FFF9}'..='\u{FFFB}',
    '\u{110BD}'..='\u{110BD}',
    '\u{110CD}'..='\u{110CD}',
    '\u{13430}'..='\u{1343F}',
    '\u{1BCA0}'..='\u{1BCA3}',
    '\u{1D173}'..='\u{1D17A}',
    '\u{E0001}'..='\u{E0001}',
    '\u{E0020}'..='\u{E007F}',
];

/// Whether `ch` is in Unicode's category Cf ([`FORMAT_CHARS`]): a
/// bidirectional control, a zero-width character, the byte order mark, a
/// tag character.
pub fn is_format_char(ch: char) -> bool {
    FORMAT_CHARS.iter().any(|range| range.contains(&ch))
}

/// What the administrator's prompt may show without being misread: no
/// character of class Cc (controls), Cf (format), Zl or Zp (line and
/// paragraph separators), and no U+FEFF. `pkexec` shows the command
/// line verbatim, and bidirectional and zero-width characters reorder or
/// hide what a person reads.
pub fn is_displayable(text: &str) -> bool {
    text.chars()
        .all(|ch| !ch.is_control() && !is_format_char(ch) && ch != '\u{2028}' && ch != '\u{2029}')
}

fn is_digest16(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The `<digest16>` of an action: the short digest of what
/// will run.
///
/// - a `script`: the SHA-256 of its bytes, `script_bytes` when given
///   (the bound file's, or the inline body), else the inline body, else
///   the `sha256` the declaration states;
/// - any other executor: the page's digest.
pub fn digest16(
    executor: &ExecutorDecl,
    script_bytes: Option<&[u8]>,
    page_digest: &Digest,
) -> String {
    if let ExecutorDecl::Script(script) = executor {
        if let Some(bytes) = script_bytes {
            return Digest::of(bytes).short().to_string();
        }
        if let Some(inline) = &script.inline {
            return Digest::of(inline.as_bytes()).short().to_string();
        }
        if let Some(declared) = script.sha256.as_deref().and_then(|hex| hex.get(..16)) {
            if is_digest16(declared) {
                return declared.to_string();
            }
        }
    }
    page_digest.short().to_string()
}

/// A run of one root action: `<verified|unverified> v1 <app> <pageId>
/// <actionId> <digest16> [<input>=<value> …]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    /// The route (`argv1`).
    pub route: Route,
    /// The page's app id (`org.hyprnux.settings` for a built-in).
    pub app: String,
    /// The page id (`builtin-<source>` for a built-in).
    pub page: String,
    /// The action.
    pub action: ActionId,
    /// 16 lowercase hexadecimal characters: [`digest16`].
    pub digest16: String,
    /// The inputs that ride in argv, by name, strictly ascending.
    pub inputs: Vec<(InputName, String)>,
}

impl CommandLine {
    /// A command line for the given parts, `inputs` in any order (they are
    /// sorted by name), checked like a parsed one: the same grammar, the
    /// same limits.
    pub fn new(
        route: Route,
        app: &str,
        page: &str,
        action: &ActionId,
        digest16: &str,
        mut inputs: Vec<(InputName, String)>,
    ) -> Result<Self, ArgvError> {
        inputs.sort_by(|a, b| a.0.cmp(&b.0));
        let line = CommandLine {
            route,
            app: app.to_string(),
            page: page.to_string(),
            action: action.clone(),
            digest16: digest16.to_string(),
            inputs,
        };
        line.check()?;
        Ok(line)
    }

    /// The grammar's rules for this value: what [`CommandLine::parse`]
    /// would accept of its [`CommandLine::to_argv`].
    pub fn check(&self) -> Result<(), ArgvError> {
        check_limits(&self.to_argv())?;
        if !is_app_key(&self.app) || self.app.starts_with("folder:") {
            return Err(ArgvError::App(self.app.clone()));
        }
        if !is_run_page_id(&self.app, &self.page) {
            return Err(ArgvError::Page(self.page.clone()));
        }
        if !is_action_id(self.action.as_str()) {
            return Err(ArgvError::Action(self.action.to_string()));
        }
        if !is_digest16(&self.digest16) {
            return Err(ArgvError::Digest(self.digest16.clone()));
        }
        for pair in self.inputs.windows(2) {
            if pair[0].0 >= pair[1].0 {
                return Err(ArgvError::Order(pair[1].0.to_string()));
            }
        }
        Ok(())
    }

    /// The arguments after `argv[0]`: `[argv1, "v1", app, page, action,
    /// digest16, name=value…]`.
    pub fn to_argv(&self) -> Vec<String> {
        let mut args = vec![
            self.route.argv1().to_string(),
            VERSION.to_string(),
            self.app.clone(),
            self.page.clone(),
            self.action.to_string(),
            self.digest16.clone(),
        ];
        args.extend(
            self.inputs
                .iter()
                .map(|(name, value)| format!("{name}={value}")),
        );
        args
    }

    /// Reads the arguments after `argv[0]` of a run.
    pub fn parse(args: &[String]) -> Result<Self, ArgvError> {
        match Call::parse(args)? {
            Call::Run(line) => Ok(line),
            _ => Err(ArgvError::Verb),
        }
    }
}

/// One page of an `accept-page` or `pin-page`:
/// `<pageId>:<digest16>[:revoked-<reason>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageEntry {
    /// The page id (a version 0 page's `id` too).
    pub page: String,
    /// The page's short digest the person saw.
    pub digest16: String,
    /// The revocation the person saw before accepting a revoked page.
    pub revoked: Option<RevocationReason>,
}

impl PageEntry {
    /// The entry as one argument.
    pub fn to_arg(&self) -> String {
        match self.revoked {
            Some(reason) => format!("{}:{}:revoked-{}", self.page, self.digest16, reason.name()),
            None => format!("{}:{}", self.page, self.digest16),
        }
    }

    /// Reads one argument.
    pub fn parse(arg: &str) -> Result<Self, ArgvError> {
        let bad = || ArgvError::Entry(arg.to_string());
        let mut parts = arg.split(':');
        let page = parts.next().ok_or_else(bad)?;
        let digest = parts.next().ok_or_else(bad)?;
        let revoked = match parts.next() {
            None => None,
            Some(token) => {
                let reason = token.strip_prefix("revoked-").ok_or_else(bad)?;
                Some(RevocationReason::from_name(reason).ok_or_else(bad)?)
            }
        };
        if parts.next().is_some() || !is_entry_page_id(page) || !is_digest16(digest) {
            return Err(bad());
        }
        Ok(PageEntry {
            page: page.to_string(),
            digest16: digest.to_string(),
            revoked,
        })
    }
}

/// `accept-page` or `pin-page`: an app key and the pages it covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesCall {
    /// An app id, or `folder:<package folder>` for version 0 pages. Never
    /// reserved.
    pub key: String,
    /// One to [`MAX_ENTRIES`] distinct pages.
    pub entries: Vec<PageEntry>,
}

/// What the helper is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Run one root action.
    Run(CommandLine),
    /// `accept-page`: copy the pages (bytes on stdin) and pin them.
    Accept(PagesCall),
    /// `pin-page`: pin pages of the system tier.
    Pin(PagesCall),
    /// `forget-page <key>`: remove every copy and pin of the app.
    Forget(String),
}

fn check_limits(args: &[String]) -> Result<(), ArgvError> {
    if args.len() > MAX_ARGS {
        return Err(ArgvError::TooManyArgs);
    }
    let mut total = 0usize;
    for arg in args {
        if arg.len() > MAX_ARG_BYTES {
            return Err(ArgvError::TooBig);
        }
        total += arg.len();
        if !is_displayable(arg) {
            return Err(ArgvError::NotDisplayable);
        }
    }
    if total > MAX_TOTAL_BYTES {
        return Err(ArgvError::TooBig);
    }
    Ok(())
}

impl Call {
    /// Reads the arguments after `argv[0]`. Every refusal names the first
    /// rule broken; none lets a path through (only ids and keys are
    /// accepted, never a `/`, `.` or `..`).
    pub fn parse(args: &[String]) -> Result<Self, ArgvError> {
        check_limits(args)?;
        let (verb, rest) = args.split_first().ok_or(ArgvError::Verb)?;
        let (version, rest) = rest.split_first().ok_or(ArgvError::Verb)?;
        if version != VERSION {
            return Err(ArgvError::Verb);
        }
        if let Some(route) = Route::from_argv1(verb) {
            return parse_run(route, rest).map(Call::Run);
        }
        match verb.as_str() {
            "accept-page" => parse_pages(rest).map(Call::Accept),
            "pin-page" => parse_pages(rest).map(Call::Pin),
            "forget-page" => match rest {
                [key] if is_app_key(key) => Ok(Call::Forget(key.clone())),
                [key] => Err(ArgvError::App(key.clone())),
                _ => Err(ArgvError::Shape),
            },
            _ => Err(ArgvError::Verb),
        }
    }

    /// The arguments after `argv[0]` this call is written as.
    pub fn to_argv(&self) -> Vec<String> {
        match self {
            Call::Run(line) => line.to_argv(),
            Call::Accept(call) => pages_argv("accept-page", call),
            Call::Pin(call) => pages_argv("pin-page", call),
            Call::Forget(key) => vec!["forget-page".into(), VERSION.into(), key.clone()],
        }
    }
}

fn pages_argv(verb: &str, call: &PagesCall) -> Vec<String> {
    let mut args = vec![verb.to_string(), VERSION.to_string(), call.key.clone()];
    args.extend(call.entries.iter().map(PageEntry::to_arg));
    args
}

fn parse_run(route: Route, rest: &[String]) -> Result<CommandLine, ArgvError> {
    let [app, page, action, digest, inputs @ ..] = rest else {
        return Err(ArgvError::Shape);
    };
    let action = ActionId::parse(action).map_err(|_| ArgvError::Action(action.clone()))?;
    let mut parsed = Vec::with_capacity(inputs.len());
    for input in inputs {
        let (name, value) = input
            .split_once('=')
            .ok_or_else(|| ArgvError::Input(input.clone()))?;
        let name = InputName::parse(name).map_err(|_| ArgvError::Input(input.clone()))?;
        parsed.push((name, value.to_string()));
    }
    let line = CommandLine {
        route,
        app: app.clone(),
        page: page.clone(),
        action,
        digest16: digest.clone(),
        inputs: parsed,
    };
    line.check()?;
    Ok(line)
}

fn parse_pages(rest: &[String]) -> Result<PagesCall, ArgvError> {
    let [key, entries @ ..] = rest else {
        return Err(ArgvError::Shape);
    };
    if !is_app_key(key) {
        return Err(ArgvError::App(key.clone()));
    }
    if is_reserved_key(key) {
        return Err(ArgvError::Reserved(key.clone()));
    }
    if entries.is_empty() || entries.len() > MAX_ENTRIES {
        return Err(ArgvError::Shape);
    }
    let mut seen = BTreeSet::new();
    let mut parsed = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = PageEntry::parse(entry)?;
        if !seen.insert(entry.page.clone()) {
            return Err(ArgvError::DuplicateEntry(entry.page));
        }
        parsed.push(entry);
    }
    Ok(PagesCall {
        key: key.clone(),
        entries: parsed,
    })
}

/// Decodes one argument of a vector table: `\s` is a space, `\p` a `|`,
/// `\n` a line feed, `\\` a backslash, `\uXXXX` and `\UXXXXXXXX` a
/// character, and a lone `\e` the empty argument. (Shell code reads the
/// same table with `sed` and `printf %b`.)
pub fn decode_vector_arg(cell: &str) -> String {
    if cell == "\\e" {
        return String::new();
    }
    let mut out = String::new();
    let mut chars = cell.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let hex = |chars: &mut std::str::Chars<'_>, digits: usize| -> char {
            let text: String = chars.by_ref().take(digits).collect();
            u32::from_str_radix(&text, 16)
                .ok()
                .and_then(char::from_u32)
                .unwrap_or_else(|| panic!("bad escape in vector cell {cell:?}"))
        };
        match chars.next() {
            Some('s') => out.push(' '),
            Some('p') => out.push('|'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some('u') => out.push(hex(&mut chars, 4)),
            Some('U') => out.push(hex(&mut chars, 8)),
            other => panic!("bad escape {other:?} in vector cell {cell:?}"),
        }
    }
    out
}

/// The arguments of a vector table's `args` cell: words separated by one
/// space, each decoded by [`decode_vector_arg`]; an empty cell is no
/// argument.
pub fn decode_vector_args(cell: &str) -> Vec<String> {
    if cell.is_empty() {
        return Vec::new();
    }
    cell.split(' ').map(decode_vector_arg).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "0123456789abcdef";

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| (*text).to_string()).collect()
    }

    #[test]
    fn the_argv_vectors_hold() {
        let table = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/vectors/actions/argv.psv"
        ));
        let mut count = 0;
        for row in table
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let cells: Vec<&str> = row.split('|').collect();
            assert_eq!(cells.len(), 3, "{row}");
            let (id, expect) = (cells[0], cells[2]);
            let words = decode_vector_args(cells[1]);
            let parsed = Call::parse(&words);
            count += 1;
            match expect.strip_prefix("refused ") {
                Some(word) => {
                    let error = parsed.expect_err(id);
                    assert_eq!(error.refusal().word(), word, "{id}: {error}");
                }
                None => {
                    let call = parsed.unwrap_or_else(|error| panic!("{id}: {error}"));
                    let kind = match &call {
                        Call::Run(_) => "run",
                        Call::Accept(_) => "accept",
                        Call::Pin(_) => "pin",
                        Call::Forget(_) => "forget",
                    };
                    assert_eq!(kind, expect, "{id}");
                    assert_eq!(call.to_argv(), words, "{id}: round trip");
                }
            }
        }
        assert!(count >= 80, "{count}");
    }

    #[test]
    fn a_run_is_built_sorted_and_round_trips() {
        let name = |text: &str| InputName::parse(text).unwrap();
        let line = CommandLine::new(
            Route::Verified,
            "org.hyprnux.settings",
            "builtin-avahi",
            &ActionId::parse("applyHostName").unwrap(),
            DIGEST,
            vec![(name("zone"), "a b".into()), (name("name"), "x=y".into())],
        )
        .unwrap();
        assert_eq!(
            line.to_argv(),
            args(&[
                "verified",
                "v1",
                "org.hyprnux.settings",
                "builtin-avahi",
                "applyHostName",
                DIGEST,
                "name=x=y",
                "zone=a b"
            ])
        );
        assert_eq!(CommandLine::parse(&line.to_argv()).unwrap(), line);
        // The same name twice is not a command line.
        assert!(matches!(
            CommandLine::new(
                Route::Verified,
                "com.example.app",
                "wifi",
                &ActionId::parse("go").unwrap(),
                DIGEST,
                vec![(name("a"), "1".into()), (name("a"), "2".into())],
            ),
            Err(ArgvError::Order(_))
        ));
    }

    #[test]
    fn the_route_rule() {
        use OutcomeClass::*;
        for (outcome, pinned, want) in [
            (Verified, false, Some(Route::Verified)),
            (Verified, true, Some(Route::Verified)),
            (ExpiredRootOnly, true, Some(Route::Unverified)),
            (ExpiredRootOnly, false, None),
            (Unverified, true, Some(Route::Unverified)),
            (Unverified, false, None),
            (Invalid, true, Some(Route::Unverified)),
            (Invalid, false, None),
            (Revoked, true, Some(Route::Unverified)),
            (Revoked, false, None),
        ] {
            assert_eq!(route(outcome, pinned), want, "{outcome:?} pinned={pinned}");
        }
        assert_eq!(Route::from_argv1("verified"), Some(Route::Verified));
        assert_eq!(Route::from_argv1("Verified"), None);
        assert_eq!(
            Route::Unverified.polkit_action(),
            "org.hyprnux.settings.run-unverified"
        );
    }

    #[test]
    fn what_the_prompt_may_show() {
        for ok in ["", "plain text", "a b=c", "héllo", "日本語", "x\u{a0}y"] {
            assert!(is_displayable(ok), "{ok:?}");
        }
        for bad in [
            "a\nb",
            "a\tb",
            "\u{0}",
            "\u{7f}",
            "\u{9b}",
            "\u{202e}",
            "\u{2066}",
            "\u{200b}",
            "\u{200c}",
            "\u{2028}",
            "\u{2029}",
            "\u{feff}",
            "\u{ad}",
            "\u{e0041}",
            "\u{61c}",
        ] {
            assert!(!is_displayable(bad), "{bad:?}");
        }
    }

    #[test]
    fn digest16_is_what_will_run() {
        use super::super::decl::ScriptDecl;
        let page = Digest::of(b"page");
        let script = |inline: Option<&str>, sha: Option<&str>| {
            ExecutorDecl::Script(ScriptDecl {
                path: None,
                sha256: sha.map(str::to_string),
                inline: inline.map(str::to_string),
                interpreter: None,
                argv: Vec::new(),
                stdin: None,
                timeout: None,
                companions: Default::default(),
                writes: Vec::new(),
                system: false,
            })
        };
        let body = Digest::of(b"echo hi");
        assert_eq!(
            digest16(&script(Some("echo hi"), None), None, &page),
            body.short()
        );
        // The bytes handed in win over the declaration.
        assert_eq!(
            digest16(
                &script(None, Some(&"0".repeat(64))),
                Some(b"echo hi"),
                &page
            ),
            body.short()
        );
        assert_eq!(
            digest16(&script(None, Some(&body.to_string())), None, &page),
            body.short()
        );
        // A malformed declared digest is not trusted.
        assert_eq!(
            digest16(&script(None, Some("XYZ")), None, &page),
            page.short()
        );
        let unit = ExecutorDecl::SystemdUnit(super::super::decl::SystemdUnitDecl {
            scope: "system".into(),
            unit: "a.service".into(),
            op: "restart".into(),
        });
        assert_eq!(digest16(&unit, None, &page), page.short());
    }

    #[test]
    fn verb_entries_round_trip() {
        for text in [
            "wifi:0123456789abcdef",
            "Keyboard.Layout:0123456789abcdef:revoked-malicious",
        ] {
            assert_eq!(PageEntry::parse(text).unwrap().to_arg(), text);
        }
        for bad in [
            "",
            "wifi",
            "wifi:",
            ":0123456789abcdef",
            "wifi:0123456789ABCDEF",
            "wifi:0123456789abcde",
            "wifi:0123456789abcdef:",
            "wifi:0123456789abcdef:revoked-",
            "wifi:0123456789abcdef:revoked-bogus",
            "wifi:0123456789abcdef:malicious",
            "wifi:0123456789abcdef:revoked-malicious:x",
            "builtin-avahi:0123456789abcdef",
            "a/b:0123456789abcdef",
        ] {
            assert!(PageEntry::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn limits() {
        let mut long = args(&["verified", "v1", "com.example.app", "wifi", "go", DIGEST]);
        long.push(format!("a={}", "x".repeat(MAX_ARG_BYTES - 1)));
        assert!(matches!(Call::parse(&long), Err(ArgvError::TooBig)));
        let mut many = args(&["verified", "v1", "com.example.app", "wifi", "go", DIGEST]);
        let names: Vec<String> = (0..80)
            .map(|i| format!("a{}={i}", char::from(b'a' + (i / 26) as u8)))
            .collect();
        many.extend(names);
        assert!(matches!(Call::parse(&many), Err(ArgvError::TooManyArgs)));
    }
}
