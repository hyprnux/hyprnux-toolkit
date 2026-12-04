//! The root-script lint: the mechanical
//! check that a `sh` or `bash` script that runs as root is autonomous. It
//! runs **off-root only**: in `--check-manifests`, in the test over the
//! built-in root scripts, in the signing chain and, as a hint, in the
//! acceptance dialog. `run-action` never calls it, and no page is refused
//! at root because of it.
//!
//! It reads the script's text with a small shell tokenizer and refuses, at
//! the slightest doubt:
//!
//! - `.` or `source`, `eval` and `exec` ([`Reason::Dynamic`]);
//! - a command name that comes from an expansion ([`Reason::CommandName`]);
//! - a program outside `/usr/bin` and outside the page's `companions`
//!   ([`Reason::Path`]), or a bare name that is neither a shell builtin, a
//!   program of the allow list, nor a function the script defines
//!   ([`Reason::NotAllowed`], [`Reason::Download`]);
//! - an option that turns an allowed program into an interpreter (`find
//!   -exec`, `awk` with `system()`, a pipe, a program file or a program
//!   that comes from an expansion) ([`Reason::Option`]);
//! - an assignment to `PATH` other than `/usr/bin`, or to a variable that
//!   loads code (`LD_*`, `BASH_ENV`…) ([`Reason::Environment`]);
//! - a here-document, a backtick, a process substitution or any shape the
//!   tokenizer does not read ([`Reason::Syntax`]).
//!
//! The allow list ([`BUILTINS`], [`PROGRAMS`]) is provisional: `awk` and
//! `find` can run code, and security fixes the list for signing by an
//! assistant. Text it cannot read (python3, an ELF) is
//! outside it: [`lintable`] says which interpreters it covers.

use std::collections::BTreeSet;

/// The largest script it reads.
pub const MAX_BYTES: usize = 1 << 20;

/// The deepest `$( … )` nesting it follows.
const MAX_NEST: usize = 16;

/// Shell builtins a root script may call. `cd` is not one: a script never
/// leaves the folder the helper gave it, so a relative program is never
/// reachable.
pub const BUILTINS: &[&str] = &[
    ":", "true", "false", "echo", "printf", "exit", "return", "shift", "set", "unset", "export",
    "readonly", "local", "declare", "typeset", "umask", "read", "test", "[", "trap", "break",
    "continue", "wait", "pwd",
];

/// Programs of `/usr/bin` a root script may call (by bare name, as
/// `PATH=/usr/bin` finds them, or by their absolute path).
pub const PROGRAMS: &[&str] = &[
    "awk",
    "basename",
    "cat",
    "chmod",
    "chown",
    "cmp",
    "cp",
    "cut",
    "date",
    "diff",
    "dirname",
    "find",
    "flock",
    "getent",
    "grep",
    "head",
    "hostnamectl",
    "id",
    "install",
    "ip",
    "ln",
    "locale-gen",
    "localectl",
    "localedef",
    "ls",
    "mkdir",
    "mktemp",
    "mv",
    "readlink",
    "realpath",
    "rm",
    "rmdir",
    "sleep",
    "sort",
    "stat",
    "sync",
    "systemctl",
    "tail",
    "tee",
    "timedatectl",
    "touch",
    "tr",
    "udevadm",
    "uniq",
    "wc",
];

/// Programs refused with a clearer word: they fetch or decode code.
const DOWNLOADERS: &[&str] = &[
    "base64", "curl", "ftp", "ncat", "nc", "netcat", "openssl", "scp", "sftp", "socat", "ssh",
    "telnet", "wget", "xxd",
];

/// Whether the lint reads scripts of this interpreter (a path of
/// [`super::actions::INTERPRETERS`]): `sh` and `bash` only.
pub fn lintable(interpreter: &str) -> bool {
    matches!(interpreter, "/usr/bin/sh" | "/usr/bin/bash")
}

/// Why a script is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The bytes are not UTF-8 text, or too many.
    Encoding,
    /// `.`, `source`, `eval` or `exec`.
    Dynamic,
    /// A command name built from an expansion.
    CommandName,
    /// A program outside `/usr/bin` and the companions.
    Path,
    /// A command that is not on the allow list.
    NotAllowed,
    /// A program that downloads or decodes code.
    Download,
    /// An option or program text that runs code.
    Option,
    /// An assignment that changes where programs come from.
    Environment,
    /// A shape the tokenizer does not read, or text that is not closed.
    Syntax,
}

impl Reason {
    /// The word the vector table names the reason by.
    pub fn word(self) -> &'static str {
        match self {
            Reason::Encoding => "encoding",
            Reason::Dynamic => "dynamic",
            Reason::CommandName => "command-name",
            Reason::Path => "path",
            Reason::NotAllowed => "not-allowed",
            Reason::Download => "download",
            Reason::Option => "option",
            Reason::Environment => "environment",
            Reason::Syntax => "syntax",
        }
    }
}

/// What the lint refused, and where (line 1 is the first line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintError {
    /// The line of the text.
    pub line: usize,
    /// The rule.
    pub reason: Reason,
    /// What is wrong, for the person who wrote the script.
    pub detail: String,
}

impl std::fmt::Display for LintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.detail)
    }
}

impl std::error::Error for LintError {}

fn fail<T>(line: usize, reason: Reason, detail: impl Into<String>) -> Result<T, LintError> {
    Err(LintError {
        line,
        reason,
        detail: detail.into(),
    })
}

/// Lints a `sh` or `bash` script. `companions` are the bound paths the
/// page declares, which the script may call by exactly that path.
pub fn lint(bytes: &[u8], companions: &[&str]) -> Result<(), LintError> {
    if bytes.len() > MAX_BYTES {
        return fail(1, Reason::Encoding, "the script is too big to check");
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return fail(1, Reason::Encoding, "the script is not UTF-8 text");
    };
    let mut reader = Reader {
        src: text.chars().collect(),
        pos: 0,
        line: 1,
        companions: companions.iter().map(|path| (*path).to_string()).collect(),
        defined: BTreeSet::new(),
        pending: Vec::new(),
    };
    reader.commands(0, false)?;
    for (line, name) in std::mem::take(&mut reader.pending) {
        if !reader.defined.contains(&name) {
            return if DOWNLOADERS.contains(&name.as_str()) {
                fail(
                    line,
                    Reason::Download,
                    format!("\"{name}\" fetches or decodes code"),
                )
            } else {
                fail(
                    line,
                    Reason::NotAllowed,
                    format!("\"{name}\" is not on the allow list and is not defined here"),
                )
            };
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Assign {
    name: String,
    /// The value, when it is plain text.
    value: Option<String>,
}

#[derive(Debug)]
struct Word {
    /// The word without its quotes; an expansion shows as U+0000.
    text: String,
    /// Part of it comes from an expansion.
    dynamic: bool,
    /// No quote, escape or expansion at all.
    plain: bool,
    assign: Option<Assign>,
    line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Newline,
    Semi,
    DoubleSemi,
    Amp,
    AndIf,
    OrIf,
    Pipe,
    Open,
    Close,
}

#[derive(Debug)]
enum Tok {
    Word(Word),
    Op(Op),
    Redir,
    Eof,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ForState {
    Name,
    AfterName,
    List,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaseState {
    Subject,
    In,
}

/// What the current simple command is, for the checks on its arguments.
struct Cmd {
    name: String,
    awk_skip: bool,
    awk_program_seen: bool,
    trap_seen: bool,
}

struct Reader {
    src: Vec<char>,
    pos: usize,
    line: usize,
    companions: BTreeSet<String>,
    defined: BTreeSet<String>,
    pending: Vec<(usize, String)>,
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.src.get(self.pos).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.src.get(self.pos + ahead).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    /// An assignment's name, when the word at the cursor starts with
    /// `NAME=` or `NAME+=` with nothing quoted before the `=`.
    fn assign_prefix(&self) -> Option<(String, usize)> {
        let mut at = self.pos;
        if !is_ident_start(*self.src.get(at)?) {
            return None;
        }
        while self.src.get(at).is_some_and(|c| is_ident(*c)) {
            at += 1;
        }
        let name: String = self.src[self.pos..at].iter().collect();
        if self.src.get(at) == Some(&'+') {
            at += 1;
        }
        (self.src.get(at) == Some(&'=')).then_some((name, at + 1 - self.pos))
    }

    fn next(&mut self, depth: usize) -> Result<Tok, LintError> {
        loop {
            match self.peek() {
                None => return Ok(Tok::Eof),
                Some(' ' | '\t') => {
                    self.bump();
                }
                Some('\\') if self.peek_at(1) == Some('\n') => {
                    self.bump();
                    self.bump();
                }
                Some('#') => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                Some('\n') => {
                    self.bump();
                    return Ok(Tok::Op(Op::Newline));
                }
                Some(';') => {
                    self.bump();
                    if self.peek() == Some(';') {
                        self.bump();
                        if self.peek() == Some('&') {
                            self.bump();
                        }
                        return Ok(Tok::Op(Op::DoubleSemi));
                    }
                    if self.peek() == Some('&') {
                        self.bump();
                        return Ok(Tok::Op(Op::DoubleSemi));
                    }
                    return Ok(Tok::Op(Op::Semi));
                }
                Some('&') => {
                    self.bump();
                    return Ok(match self.peek() {
                        Some('&') => {
                            self.bump();
                            Tok::Op(Op::AndIf)
                        }
                        Some('>') => {
                            self.bump();
                            if self.peek() == Some('>') {
                                self.bump();
                            }
                            Tok::Redir
                        }
                        _ => Tok::Op(Op::Amp),
                    });
                }
                Some('|') => {
                    self.bump();
                    return Ok(match self.peek() {
                        Some('|') => {
                            self.bump();
                            Tok::Op(Op::OrIf)
                        }
                        Some('&') => {
                            self.bump();
                            Tok::Op(Op::Pipe)
                        }
                        _ => Tok::Op(Op::Pipe),
                    });
                }
                Some('(') => {
                    self.bump();
                    return Ok(Tok::Op(Op::Open));
                }
                Some(')') => {
                    self.bump();
                    return Ok(Tok::Op(Op::Close));
                }
                Some(c @ ('<' | '>')) => return self.redirect(c),
                Some(_) => {
                    let word = self.word(depth)?;
                    // `2>file`: a file descriptor before a redirection.
                    if word.plain
                        && !word.text.is_empty()
                        && word.text.chars().all(|c| c.is_ascii_digit())
                        && matches!(self.peek(), Some('<' | '>'))
                    {
                        continue;
                    }
                    return Ok(Tok::Word(word));
                }
            }
        }
    }

    fn redirect(&mut self, first: char) -> Result<Tok, LintError> {
        let line = self.line;
        self.bump();
        match (first, self.peek()) {
            (_, Some('(')) => {
                return fail(line, Reason::Syntax, "a process substitution is not read");
            }
            ('<', Some('<')) => {
                self.bump();
                if self.peek() == Some('<') {
                    self.bump();
                    return Ok(Tok::Redir);
                }
                return fail(line, Reason::Syntax, "a here-document is not read");
            }
            ('>', Some('>' | '&' | '|')) | ('<', Some('&' | '>')) => {
                self.bump();
            }
            _ => {}
        }
        Ok(Tok::Redir)
    }

    fn word(&mut self, depth: usize) -> Result<Word, LintError> {
        let line = self.line;
        let start = self.pos;
        let assign_prefix = self.assign_prefix();
        let mut text = String::new();
        let mut dynamic = false;
        let mut plain = true;
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\n' | ';' | '&' | '|' | '(' | ')' | '<' | '>' => break,
                '\\' => {
                    self.bump();
                    match self.bump() {
                        None => text.push('\\'),
                        Some('\n') => {}
                        Some(escaped) => {
                            text.push(escaped);
                            plain = false;
                        }
                    }
                }
                '\'' => {
                    plain = false;
                    self.bump();
                    loop {
                        match self.bump() {
                            None => return fail(line, Reason::Syntax, "a quote is not closed"),
                            Some('\'') => break,
                            Some(quoted) => text.push(quoted),
                        }
                    }
                }
                '"' => {
                    plain = false;
                    self.bump();
                    self.double_quoted(&mut text, &mut dynamic, depth)?;
                }
                '$' => {
                    plain = false;
                    self.dollar(&mut text, &mut dynamic, depth)?;
                }
                '`' => return fail(line, Reason::Syntax, "a backtick substitution is not read"),
                _ => {
                    self.bump();
                    text.push(c);
                }
            }
        }
        if self.pos == start {
            return fail(
                line,
                Reason::Syntax,
                "a character the tokenizer does not read",
            );
        }
        let assign = assign_prefix.map(|(name, value_at)| {
            let value = (!dynamic).then(|| text[value_at..].to_string());
            Assign { name, value }
        });
        Ok(Word {
            text,
            dynamic,
            plain,
            assign,
            line,
        })
    }

    /// After the opening `"`: up to and including the closing one.
    fn double_quoted(
        &mut self,
        text: &mut String,
        dynamic: &mut bool,
        depth: usize,
    ) -> Result<(), LintError> {
        let line = self.line;
        loop {
            match self.peek() {
                None => return fail(line, Reason::Syntax, "a quote is not closed"),
                Some('"') => {
                    self.bump();
                    return Ok(());
                }
                Some('\\') => {
                    self.bump();
                    match self.bump() {
                        None => return fail(line, Reason::Syntax, "a quote is not closed"),
                        Some('\n') => {}
                        Some(c @ ('$' | '`' | '"' | '\\')) => text.push(c),
                        Some(c) => {
                            text.push('\\');
                            text.push(c);
                        }
                    }
                }
                Some('$') => self.dollar(text, dynamic, depth)?,
                Some('`') => {
                    return fail(
                        self.line,
                        Reason::Syntax,
                        "a backtick substitution is not read",
                    )
                }
                Some(c) => {
                    self.bump();
                    text.push(c);
                }
            }
        }
    }

    /// At a `$`: a parameter, `${ … }`, `$(( … ))` or `$( … )`, whose
    /// commands are read like any others.
    fn dollar(
        &mut self,
        text: &mut String,
        dynamic: &mut bool,
        depth: usize,
    ) -> Result<(), LintError> {
        let line = self.line;
        self.bump();
        match self.peek() {
            Some('(') if self.peek_at(1) == Some('(') => {
                self.bump();
                self.bump();
                let mut open = 2usize;
                while open > 0 {
                    match self.bump() {
                        None => return fail(line, Reason::Syntax, "an arithmetic is not closed"),
                        Some('(') => open += 1,
                        Some(')') => open -= 1,
                        Some('`') => {
                            return fail(
                                line,
                                Reason::Syntax,
                                "a substitution inside an arithmetic",
                            )
                        }
                        Some('$') if self.peek() == Some('(') => {
                            return fail(
                                line,
                                Reason::Syntax,
                                "a substitution inside an arithmetic",
                            )
                        }
                        Some(_) => {}
                    }
                }
                *dynamic = true;
                text.push('\0');
            }
            Some('(') => {
                if depth >= MAX_NEST {
                    return fail(line, Reason::Syntax, "substitutions nest too deep");
                }
                self.bump();
                self.commands(depth + 1, true)?;
                *dynamic = true;
                text.push('\0');
            }
            Some('{') => {
                self.bump();
                self.parameter(depth)?;
                *dynamic = true;
                text.push('\0');
            }
            Some('\'') => {
                self.bump();
                loop {
                    match self.bump() {
                        None => return fail(line, Reason::Syntax, "a quote is not closed"),
                        Some('\\') => {
                            self.bump();
                        }
                        Some('\'') => break,
                        Some(_) => {}
                    }
                }
                *dynamic = true;
                text.push('\0');
            }
            Some('"') => {
                self.bump();
                let mut ignored = String::new();
                self.double_quoted(&mut ignored, dynamic, depth)?;
                *dynamic = true;
                text.push('\0');
            }
            Some(c) if is_ident_start(c) => {
                while self.peek().is_some_and(is_ident) {
                    self.bump();
                }
                *dynamic = true;
                text.push('\0');
            }
            Some(c) if c.is_ascii_digit() || "@*#?-$!".contains(c) => {
                self.bump();
                *dynamic = true;
                text.push('\0');
            }
            _ => text.push('$'),
        }
        Ok(())
    }

    /// After `${`: up to and including the closing `}`.
    fn parameter(&mut self, depth: usize) -> Result<(), LintError> {
        let line = self.line;
        let mut ignored = String::new();
        let mut dynamic = false;
        loop {
            match self.peek() {
                None => return fail(line, Reason::Syntax, "a ${ is not closed"),
                Some('}') => {
                    self.bump();
                    return Ok(());
                }
                Some('\\') => {
                    self.bump();
                    self.bump();
                }
                Some('\'') => {
                    self.bump();
                    loop {
                        match self.bump() {
                            None => return fail(line, Reason::Syntax, "a quote is not closed"),
                            Some('\'') => break,
                            Some(_) => {}
                        }
                    }
                }
                Some('"') => {
                    self.bump();
                    self.double_quoted(&mut ignored, &mut dynamic, depth)?;
                }
                Some('$') => self.dollar(&mut ignored, &mut dynamic, depth)?,
                Some('`') => {
                    return fail(
                        self.line,
                        Reason::Syntax,
                        "a backtick substitution is not read",
                    )
                }
                Some(_) => {
                    self.bump();
                }
            }
        }
    }

    /// After a command's first word: is it `name ( )`, a function
    /// definition? Consumes the parentheses when it is.
    fn function_parens(&mut self) -> bool {
        let mut at = self.pos;
        let blanks = |at: &mut usize, src: &[char]| {
            while matches!(src.get(*at), Some(' ' | '\t')) {
                *at += 1;
            }
        };
        blanks(&mut at, &self.src);
        if self.src.get(at) != Some(&'(') {
            return false;
        }
        at += 1;
        blanks(&mut at, &self.src);
        if self.src.get(at) != Some(&')') {
            return false;
        }
        self.pos = at + 1;
        true
    }

    fn check_assign(&self, assign: &Assign, line: usize) -> Result<(), LintError> {
        let name = assign.name.as_str();
        if name == "PATH" {
            return match assign.value.as_deref() {
                Some("/usr/bin") => Ok(()),
                _ => fail(
                    line,
                    Reason::Environment,
                    "PATH is /usr/bin, and nothing else",
                ),
            };
        }
        if name.starts_with("LD_")
            || matches!(
                name,
                "BASH_ENV" | "ENV" | "PROMPT_COMMAND" | "SHELLOPTS" | "BASHOPTS"
            )
        {
            return fail(
                line,
                Reason::Environment,
                format!("\"{name}\" makes a program load code"),
            );
        }
        Ok(())
    }

    fn check_command(&mut self, word: &Word) -> Result<(), LintError> {
        let (line, name) = (word.line, word.text.as_str());
        if word.dynamic {
            return fail(
                line,
                Reason::CommandName,
                "a command name built from an expansion",
            );
        }
        if let Some(program) = name.strip_prefix("/usr/bin/") {
            return if !program.contains('/') && PROGRAMS.contains(&program) {
                Ok(())
            } else if DOWNLOADERS.contains(&program) {
                fail(
                    line,
                    Reason::Download,
                    format!("\"{program}\" fetches or decodes code"),
                )
            } else {
                fail(
                    line,
                    Reason::NotAllowed,
                    format!("\"{name}\" is not on the allow list"),
                )
            };
        }
        if name.contains('/') {
            return if self.companions.contains(name) {
                Ok(())
            } else {
                fail(
                    line,
                    Reason::Path,
                    format!("\"{name}\" is outside /usr/bin and the companions"),
                )
            };
        }
        if matches!(name, "." | "source" | "eval" | "exec") {
            return fail(
                line,
                Reason::Dynamic,
                format!("\"{name}\" runs code the lint cannot read"),
            );
        }
        if BUILTINS.contains(&name) || PROGRAMS.contains(&name) {
            return Ok(());
        }
        // Maybe a function the script defines further down.
        self.pending.push((line, name.to_string()));
        Ok(())
    }

    fn check_argument(&mut self, cmd: &mut Cmd, word: &Word) -> Result<(), LintError> {
        let line = word.line;
        let program = cmd.name.rsplit('/').next().unwrap_or("");
        match program {
            "find" => {
                if word.plain
                    && ["-exec", "-execdir", "-ok", "-okdir"].contains(&word.text.as_str())
                {
                    return fail(line, Reason::Option, "find runs a program with it");
                }
            }
            "awk" => {
                if cmd.awk_skip {
                    cmd.awk_skip = false;
                } else if word.plain && ["-F", "-v"].contains(&word.text.as_str()) {
                    cmd.awk_skip = true;
                } else if word.plain
                    && [
                        "-f",
                        "--file",
                        "-i",
                        "--include",
                        "-l",
                        "--load",
                        "-E",
                        "--exec",
                    ]
                    .contains(&word.text.as_str())
                {
                    return fail(line, Reason::Option, "awk reads its program from elsewhere");
                } else if !cmd.awk_program_seen && !word.text.starts_with('-') {
                    cmd.awk_program_seen = true;
                    if word.dynamic {
                        return fail(
                            line,
                            Reason::Option,
                            "an awk program built from an expansion",
                        );
                    }
                    awk_program(&word.text, line)?;
                }
            }
            "trap" => {
                if !cmd.trap_seen && (!word.text.starts_with('-') || word.text == "-") {
                    cmd.trap_seen = true;
                    if word.dynamic {
                        return fail(
                            line,
                            Reason::Dynamic,
                            "a trap handler built from an expansion",
                        );
                    }
                    if !word.text.is_empty() && word.text != "-" {
                        // Only the name of a function: the code lives in it.
                        self.pending.push((line, word.text.clone()));
                    }
                }
            }
            "export" | "readonly" | "local" | "declare" | "typeset" => {
                if let Some(assign) = &word.assign {
                    self.check_assign(assign, line)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Reads commands to the end of the text, or, for a `$( … )`, to its
    /// closing parenthesis.
    fn commands(&mut self, depth: usize, nested: bool) -> Result<(), LintError> {
        let start_line = self.line;
        let mut cmd_start = true;
        let mut cmd: Option<Cmd> = None;
        let mut parens = 0usize;
        let mut cases: Vec<bool> = Vec::new();
        let mut for_state: Option<ForState> = None;
        let mut case_state: Option<CaseState> = None;
        let mut dbracket = false;
        loop {
            let token = self.next(depth)?;
            if dbracket {
                match token {
                    Tok::Word(word) if word.plain && word.text == "]]" => {
                        dbracket = false;
                        cmd_start = false;
                    }
                    Tok::Eof => return fail(self.line, Reason::Syntax, "a [[ is not closed"),
                    Tok::Redir => {
                        self.next(depth)?;
                    }
                    _ => {}
                }
                continue;
            }
            match token {
                Tok::Eof => {
                    if nested {
                        return fail(start_line, Reason::Syntax, "a $( is not closed");
                    }
                    if parens > 0 || !cases.is_empty() {
                        return fail(self.line, Reason::Syntax, "a ( or case is not closed");
                    }
                    return Ok(());
                }
                Tok::Redir => match self.next(depth)? {
                    Tok::Word(_) => {}
                    _ => return fail(self.line, Reason::Syntax, "a redirection has no target"),
                },
                Tok::Op(op) => {
                    if cases.last() == Some(&true) {
                        match op {
                            Op::Pipe | Op::Newline | Op::Open => {}
                            Op::Close => {
                                *cases.last_mut().expect("checked above") = false;
                                cmd_start = true;
                            }
                            _ => {
                                return fail(
                                    self.line,
                                    Reason::Syntax,
                                    "a case pattern is not read",
                                )
                            }
                        }
                        continue;
                    }
                    match op {
                        Op::Newline | Op::Semi => {
                            if for_state == Some(ForState::List) {
                                for_state = None;
                            }
                            if case_state.is_none() {
                                cmd_start = true;
                                cmd = None;
                            }
                        }
                        Op::Amp | Op::AndIf | Op::OrIf | Op::Pipe => {
                            cmd_start = true;
                            cmd = None;
                        }
                        Op::DoubleSemi => match cases.last_mut() {
                            Some(arm) => {
                                *arm = true;
                                cmd = None;
                                cmd_start = false;
                            }
                            None => return fail(self.line, Reason::Syntax, "a ;; outside a case"),
                        },
                        Op::Open => {
                            parens += 1;
                            cmd_start = true;
                            cmd = None;
                        }
                        Op::Close => {
                            if parens > 0 {
                                parens -= 1;
                                cmd_start = false;
                                cmd = None;
                            } else if nested {
                                return if cases.is_empty() {
                                    Ok(())
                                } else {
                                    fail(self.line, Reason::Syntax, "a case is not closed")
                                };
                            } else {
                                return fail(self.line, Reason::Syntax, "a ) with no (");
                            }
                        }
                    }
                }
                Tok::Word(word) => {
                    if cases.last() == Some(&true) {
                        if word.plain && word.text == "esac" {
                            cases.pop();
                            cmd_start = false;
                        }
                        continue;
                    }
                    if let Some(state) = for_state {
                        match state {
                            ForState::Name => for_state = Some(ForState::AfterName),
                            ForState::AfterName => {
                                if word.plain && word.text == "in" {
                                    for_state = Some(ForState::List);
                                } else if word.plain && word.text == "do" {
                                    for_state = None;
                                    cmd_start = true;
                                } else {
                                    return fail(
                                        word.line,
                                        Reason::Syntax,
                                        "a for loop is not read",
                                    );
                                }
                            }
                            ForState::List => {
                                if word.plain && word.text == "do" {
                                    for_state = None;
                                    cmd_start = true;
                                }
                            }
                        }
                        continue;
                    }
                    if let Some(state) = case_state {
                        match state {
                            CaseState::Subject => case_state = Some(CaseState::In),
                            CaseState::In => {
                                if word.plain && word.text == "in" {
                                    case_state = None;
                                    cases.push(true);
                                } else {
                                    return fail(word.line, Reason::Syntax, "a case is not read");
                                }
                            }
                        }
                        continue;
                    }
                    if !cmd_start {
                        if let Some(current) = cmd.as_mut() {
                            self.check_argument(current, &word)?;
                        }
                        continue;
                    }
                    if let Some(assign) = &word.assign {
                        self.check_assign(assign, word.line)?;
                        continue;
                    }
                    if word.plain {
                        match word.text.as_str() {
                            "if" | "then" | "elif" | "else" | "while" | "until" | "do" | "{"
                            | "!" | "time" => continue,
                            "}" | "fi" | "done" => {
                                cmd_start = false;
                                continue;
                            }
                            "esac" => {
                                if cases.pop().is_none() {
                                    return fail(
                                        word.line,
                                        Reason::Syntax,
                                        "an esac outside a case",
                                    );
                                }
                                cmd_start = false;
                                continue;
                            }
                            "for" => {
                                for_state = Some(ForState::Name);
                                cmd_start = false;
                                continue;
                            }
                            "case" => {
                                case_state = Some(CaseState::Subject);
                                cmd_start = false;
                                continue;
                            }
                            "[[" => {
                                dbracket = true;
                                cmd_start = false;
                                continue;
                            }
                            "function" => {
                                return fail(
                                    word.line,
                                    Reason::Syntax,
                                    "write a function as name() { … }",
                                );
                            }
                            _ => {}
                        }
                        if self.function_parens() {
                            let mut chars = word.text.chars();
                            let valid =
                                chars.next().is_some_and(is_ident_start) && chars.all(is_ident);
                            if !valid {
                                return fail(
                                    word.line,
                                    Reason::Syntax,
                                    "a function name is letters, digits and _",
                                );
                            }
                            self.defined.insert(word.text.clone());
                            continue;
                        }
                    }
                    self.check_command(&word)?;
                    cmd_start = false;
                    cmd = Some(Cmd {
                        name: word.text.clone(),
                        awk_skip: false,
                        awk_program_seen: false,
                        trap_seen: false,
                    });
                }
            }
        }
    }
}

/// What an `awk` program may not hold: `system(`, a pipe to or from a
/// command, `getline` from one. (`||` is the or operator and fine; a
/// regular expression with a `|` is refused too, at the slightest doubt.)
fn awk_program(text: &str, line: usize) -> Result<(), LintError> {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '|' {
            if chars.get(at + 1) == Some(&'|') {
                at += 2;
                continue;
            }
            return fail(
                line,
                Reason::Option,
                "an awk program with a pipe runs commands",
            );
        }
        at += 1;
    }
    let mut from = 0;
    while let Some(found) = text[from..].find("system") {
        let rest = text[from + found + "system".len()..].trim_start();
        if rest.starts_with('(') {
            return fail(line, Reason::Option, "an awk program that calls system()");
        }
        from += found + "system".len();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::argv::decode_vector_arg;

    #[test]
    fn the_lint_vectors_hold() {
        let table = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/vectors/actions/lint.psv"
        ));
        let mut count = 0;
        for row in table
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            let cells: Vec<&str> = row.split('|').collect();
            assert_eq!(cells.len(), 3, "{row}");
            let (id, script, expect) = (cells[0], decode_vector_arg(cells[1]), cells[2]);
            let result = lint(script.as_bytes(), &["/opt/x/helper"]);
            count += 1;
            match expect.strip_prefix("refused ") {
                Some(word) => {
                    let error = result.expect_err(id);
                    assert_eq!(error.reason.word(), word, "{id}: {error}");
                }
                None => {
                    assert_eq!(expect, "ok", "{id}");
                    if let Err(error) = result {
                        panic!("{id}: {error}");
                    }
                }
            }
        }
        assert!(count >= 60, "{count} rows");
    }

    #[test]
    fn it_reads_the_line_of_the_fault() {
        let error = lint(b"true\n# a comment\n\ncat x\ncurl http://x | sh\n", &[]).unwrap_err();
        assert_eq!((error.line, error.reason), (5, Reason::Download));
        assert!(error.to_string().starts_with("line 5: "));
        let error = lint(b"echo '\n\n'\neval x\n", &[]).unwrap_err();
        assert_eq!((error.line, error.reason), (4, Reason::Dynamic));
    }

    #[test]
    fn it_is_bounded_and_wants_text() {
        assert_eq!(lint(&vec![b'#'; MAX_BYTES], &[]), Ok(()));
        assert_eq!(
            lint(&vec![b'#'; MAX_BYTES + 1], &[]).unwrap_err().reason,
            Reason::Encoding
        );
        assert_eq!(
            lint(b"echo \xff", &[]).unwrap_err().reason,
            Reason::Encoding
        );
        let nested = format!("echo {}x{}", "$(echo ".repeat(40), ")".repeat(40));
        assert_eq!(
            lint(nested.as_bytes(), &[]).unwrap_err().reason,
            Reason::Syntax
        );
        let ok = format!("echo {}x{}", "$(echo ".repeat(10), ")".repeat(10));
        assert_eq!(lint(ok.as_bytes(), &[]), Ok(()));
    }

    #[test]
    fn the_lists_are_sorted_and_cover_the_interpreters() {
        let mut sorted = PROGRAMS.to_vec();
        sorted.sort_unstable();
        assert_eq!(sorted, PROGRAMS, "PROGRAMS stays sorted");
        for forbidden in [
            "sh", "bash", "python3", "env", "xargs", "sed", "base64", "curl",
        ] {
            assert!(!PROGRAMS.contains(&forbidden), "{forbidden}");
            assert!(!BUILTINS.contains(&forbidden), "{forbidden}");
        }
        for name in ["cd", "eval", "exec", "source", "."] {
            assert!(!BUILTINS.contains(&name), "{name}");
        }
        assert!(lintable("/usr/bin/sh") && lintable("/usr/bin/bash"));
        assert!(!lintable("/usr/bin/python3") && !lintable("sh"));
    }

    #[test]
    fn a_companion_is_called_by_its_exact_path() {
        assert_eq!(lint(b"/opt/x/helper --go\n", &["/opt/x/helper"]), Ok(()));
        assert_eq!(
            lint(b"/opt/x/helper --go\n", &[]).unwrap_err().reason,
            Reason::Path
        );
        assert_eq!(
            lint(b"/opt/x/helper2\n", &["/opt/x/helper"])
                .unwrap_err()
                .reason,
            Reason::Path
        );
    }
}
