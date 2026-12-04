//! A `text` input's `pattern`: a subset of Rust `regex` syntax,
//! matched against the whole value, in time linear in the value's length
//! (a Thompson NFA, never backtracking), with no new dependency.
//!
//! What it reads, each meaning exactly what it means for the `regex`
//! crate: literal characters; `.`; classes `[a-z0-9_-]` and `[^…]` with
//! ranges and escaped characters; groups `( )` and `(?: )`; alternation
//! `|`; the repetitions `?`, `*`, `+`, `{n}`, `{n,}`, `{n,m}` (a lazy `?`
//! after them changes nothing in a whole match, so it is read too); `^` at
//! the very start and `$` at the very end (no-ops: the match is whole
//! anyway); and `\` before a character the syntax uses (`\.`, `\-`,
//! `\(`…). Anything else (`\d`, `\w`, `\s`, `\b`, `\p{…}`, `\x…`,
//! back-references, look-arounds, flags, character class set operations)
//! is refused when the page loads, naming what it met, so a pattern never
//! means one thing here and another in the administrator helper.

/// The longest pattern read.
pub const MAX_PATTERN: usize = 512;
/// The most NFA instructions a pattern compiles to (a `{n,m}` repeats its
/// part).
pub const MAX_PROGRAM: usize = 8192;
/// The largest count of a `{n}`, `{n,}` or `{n,m}`.
pub const MAX_REPEAT: u32 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Empty,
    /// Characters within one of the ranges (`negated`: outside all).
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Any,
    Concat(Vec<Node>),
    Alt(Vec<Node>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Inst {
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Any,
    Split(usize, usize),
    Jmp(usize),
    Match,
}

/// A compiled pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    program: Vec<Inst>,
}

impl Pattern {
    /// Compiles `pattern`, or says what it can't read.
    pub fn compile(pattern: &str) -> Result<Self, String> {
        if pattern.len() > MAX_PATTERN {
            return Err(format!("is longer than {MAX_PATTERN} bytes"));
        }
        let mut parser = Parser {
            chars: pattern.chars().collect(),
            at: 0,
        };
        if parser.peek() == Some('^') {
            parser.at += 1;
        }
        let node = parser.alternation()?;
        if parser.peek() == Some('$') && parser.at + 1 == parser.chars.len() {
            parser.at += 1;
        }
        if let Some(c) = parser.peek() {
            return Err(format!("has an unexpected \"{c}\""));
        }
        let mut program = Vec::new();
        emit(&node, &mut program)?;
        program.push(Inst::Match);
        Ok(Self { program })
    }

    /// Whether `value` matches the whole pattern.
    pub fn matches(&self, value: &str) -> bool {
        let mut current = Vec::new();
        let mut seen = vec![false; self.program.len()];
        self.add(0, &mut current, &mut seen);
        for c in value.chars() {
            let mut next = Vec::new();
            let mut seen = vec![false; self.program.len()];
            for &pc in &current {
                let step = match &self.program[pc] {
                    Inst::Class { ranges, negated } => {
                        ranges.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c)) != *negated
                    }
                    Inst::Any => c != '\n',
                    _ => false,
                };
                if step {
                    self.add(pc + 1, &mut next, &mut seen);
                }
            }
            if next.is_empty() {
                return false;
            }
            current = next;
        }
        current.iter().any(|&pc| self.program[pc] == Inst::Match)
    }

    /// Adds `pc` and every state reached from it without a character.
    fn add(&self, pc: usize, list: &mut Vec<usize>, seen: &mut [bool]) {
        let mut stack = vec![pc];
        while let Some(pc) = stack.pop() {
            if seen[pc] {
                continue;
            }
            seen[pc] = true;
            match self.program[pc] {
                Inst::Split(a, b) => {
                    stack.push(b);
                    stack.push(a);
                }
                Inst::Jmp(to) => stack.push(to),
                _ => list.push(pc),
            }
        }
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
}

/// The characters `\` may escape.
const ESCAPABLE: &str = "\\.+*?()|[]{}^$-/#&~ ";

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn alternation(&mut self) -> Result<Node, String> {
        let mut branches = vec![self.concat()?];
        while self.peek() == Some('|') {
            self.at += 1;
            branches.push(self.concat()?);
        }
        Ok(if branches.len() == 1 {
            branches.remove(0)
        } else {
            Node::Alt(branches)
        })
    }

    fn concat(&mut self) -> Result<Node, String> {
        let mut parts = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' || c == ')' {
                break;
            }
            if c == '$' && self.at + 1 == self.chars.len() {
                break;
            }
            let atom = self.atom()?;
            parts.push(self.repetition(atom)?);
        }
        Ok(match parts.len() {
            0 => Node::Empty,
            1 => parts.remove(0),
            _ => Node::Concat(parts),
        })
    }

    fn atom(&mut self) -> Result<Node, String> {
        let c = self.next().ok_or("ends too soon")?;
        match c {
            '(' => {
                if self.peek() == Some('?') {
                    self.at += 1;
                    if self.next() != Some(':') {
                        return Err("uses a group flag or a look-around, which is not read".into());
                    }
                }
                let inner = self.alternation()?;
                if self.next() != Some(')') {
                    return Err("has a \"(\" that is not closed".into());
                }
                Ok(inner)
            }
            '[' => self.class(),
            '.' => Ok(Node::Any),
            '\\' => {
                let escaped = self.escaped()?;
                Ok(Node::Class {
                    ranges: vec![(escaped, escaped)],
                    negated: false,
                })
            }
            '*' | '+' | '?' | '{' => Err(format!("has a \"{c}\" with nothing to repeat")),
            '^' | '$' => Err(format!("has a \"{c}\" inside it (only at its very ends)")),
            ']' | '}' => Err(format!("has an unmatched \"{c}\"")),
            c => Ok(Node::Class {
                ranges: vec![(c, c)],
                negated: false,
            }),
        }
    }

    fn escaped(&mut self) -> Result<char, String> {
        let c = self.next().ok_or("ends with a lone \"\\\"")?;
        if ESCAPABLE.contains(c) {
            Ok(c)
        } else {
            Err(format!(
                "uses \"\\{c}\", which is not read (write a class such as [0-9] instead)"
            ))
        }
    }

    fn class(&mut self) -> Result<Node, String> {
        let negated = self.peek() == Some('^');
        if negated {
            self.at += 1;
        }
        let mut ranges = Vec::new();
        let mut first = true;
        loop {
            let c = self.next().ok_or("has a \"[\" that is not closed")?;
            let lo = match c {
                ']' if !first => break,
                '\\' => self.escaped()?,
                '[' => return Err("nests a \"[\" in a class, which is not read".into()),
                '&' | '~' if self.peek() == Some(c) => {
                    return Err("uses a class set operation, which is not read".into())
                }
                '-' if self.peek() == Some('-') => {
                    return Err("uses a class set operation, which is not read".into())
                }
                c => c,
            };
            first = false;
            if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                self.at += 1;
                let hi = match self.next().ok_or("has a \"[\" that is not closed")? {
                    '\\' => self.escaped()?,
                    '[' => return Err("nests a \"[\" in a class, which is not read".into()),
                    c => c,
                };
                if hi < lo {
                    return Err(format!("has the range {lo}-{hi}, which is backwards"));
                }
                ranges.push((lo, hi));
            } else {
                ranges.push((lo, lo));
            }
        }
        Ok(Node::Class { ranges, negated })
    }

    fn repetition(&mut self, atom: Node) -> Result<Node, String> {
        let (min, max) = match self.peek() {
            Some('?') => (0, Some(1)),
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('{') => {
                self.at += 1;
                let min = self.number()?;
                let max = match self.next() {
                    Some('}') => Some(min),
                    Some(',') if self.peek() == Some('}') => {
                        self.at += 1;
                        None
                    }
                    Some(',') => {
                        let max = self.number()?;
                        if self.next() != Some('}') {
                            return Err("has a repetition that is not closed".into());
                        }
                        if max < min {
                            return Err(format!("repeats {{{min},{max}}}, which is backwards"));
                        }
                        Some(max)
                    }
                    _ => return Err("has a repetition that is not closed".into()),
                };
                self.at -= 1; // the shared step below moves past the last character
                (min, max)
            }
            _ => return Ok(atom),
        };
        self.at += 1;
        if self.peek() == Some('?') {
            self.at += 1; // lazy: the same whole match
        }
        if matches!(self.peek(), Some('?' | '*' | '+' | '{')) {
            return Err("repeats a repetition".into());
        }
        Ok(Node::Repeat {
            node: Box::new(atom),
            min,
            max,
        })
    }

    fn number(&mut self) -> Result<u32, String> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits: String = self.chars[start..self.at].iter().collect();
        digits
            .parse::<u32>()
            .ok()
            .filter(|n| *n <= MAX_REPEAT)
            .ok_or_else(|| {
                format!("has a repetition count that is not a number up to {MAX_REPEAT}")
            })
    }
}

fn emit(node: &Node, program: &mut Vec<Inst>) -> Result<(), String> {
    if program.len() > MAX_PROGRAM {
        return Err(format!(
            "compiles to more than {MAX_PROGRAM} steps (repeat less)"
        ));
    }
    match node {
        Node::Empty => {}
        Node::Class { ranges, negated } => program.push(Inst::Class {
            ranges: ranges.clone(),
            negated: *negated,
        }),
        Node::Any => program.push(Inst::Any),
        Node::Concat(parts) => {
            for part in parts {
                emit(part, program)?;
            }
        }
        Node::Alt(branches) => {
            let mut jumps = Vec::new();
            for (i, branch) in branches.iter().enumerate() {
                if i + 1 < branches.len() {
                    let split = program.len();
                    program.push(Inst::Split(split + 1, 0));
                    emit(branch, program)?;
                    jumps.push(program.len());
                    program.push(Inst::Jmp(0));
                    let next = program.len();
                    program[split] = Inst::Split(split + 1, next);
                } else {
                    emit(branch, program)?;
                }
            }
            let end = program.len();
            for jump in jumps {
                program[jump] = Inst::Jmp(end);
            }
        }
        Node::Repeat { node, min, max } => {
            for _ in 0..*min {
                emit(node, program)?;
            }
            match max {
                None => {
                    let split = program.len();
                    program.push(Inst::Split(split + 1, 0));
                    emit(node, program)?;
                    program.push(Inst::Jmp(split));
                    let end = program.len();
                    program[split] = Inst::Split(split + 1, end);
                }
                Some(max) => {
                    let mut splits = Vec::new();
                    for _ in *min..*max {
                        splits.push(program.len());
                        program.push(Inst::Split(0, 0));
                        emit(node, program)?;
                    }
                    let end = program.len();
                    for split in splits {
                        program[split] = Inst::Split(split + 1, end);
                    }
                }
            }
        }
    }
    if program.len() > MAX_PROGRAM {
        return Err(format!(
            "compiles to more than {MAX_PROGRAM} steps (repeat less)"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, value: &str) -> bool {
        Pattern::compile(pattern).unwrap().matches(value)
    }

    #[test]
    fn the_host_name_pattern_of_the_standard_matches_whole_values() {
        let host = "[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?";
        assert!(m(host, "a"));
        assert!(m(host, "my-box-1"));
        assert!(!m(host, "-box"));
        assert!(!m(host, "box-"));
        assert!(!m(host, "my box"));
        assert!(!m(host, &"a".repeat(64)));
        assert!(m(host, &"a".repeat(63)));
        assert!(m(&format!("^{host}$"), "box"));
    }

    #[test]
    fn the_subset_reads_alternation_groups_and_repetitions() {
        assert!(m("ab|cd", "cd"));
        assert!(!m("ab|cd", "abcd"));
        assert!(m("(?:ab)+", "ababab"));
        assert!(m("a{2,}", "aaaa"));
        assert!(!m("a{2,}", "a"));
        assert!(m("a{3}", "aaa"));
        assert!(m("[^0-9]*", "abc"));
        assert!(!m("[^0-9]*", "a1"));
        assert!(m("[a\\-z]", "-"));
        assert!(m("[-a]", "-"));
        assert!(m("a\\.b", "a.b"));
        assert!(!m("a\\.b", "axb"));
        assert!(m(".+", "anything"));
        assert!(m("", ""));
        assert!(m("(a*)*", "aaaa"), "an empty loop ends");
        assert!(m("a+?", "aaa"));
    }

    #[test]
    fn what_the_subset_does_not_read_is_refused_by_name() {
        for (pattern, says) in [
            ("\\d+", "\\d"),
            ("\\w", "\\w"),
            ("(?=a)", "look-around"),
            ("(?i)a", "flag"),
            ("[[:alpha:]]", "nests"),
            ("[a&&b]", "set operation"),
            ("a**", "repeats a repetition"),
            ("*a", "nothing to repeat"),
            ("a^b", "very ends"),
            ("(ab", "not closed"),
            ("[ab", "not closed"),
            ("a{2,1}", "backwards"),
            ("[z-a]", "backwards"),
            ("a{1001}", "up to 1000"),
        ] {
            let error = Pattern::compile(pattern).unwrap_err();
            assert!(error.contains(says), "{pattern}: {error}");
        }
        assert!(Pattern::compile(&"a".repeat(MAX_PATTERN + 1)).is_err());
        assert!(Pattern::compile("(a{1000}){1000}").is_err());
    }

    #[test]
    fn a_long_value_is_matched_in_linear_time() {
        let started = std::time::Instant::now();
        assert!(!m("(a|aa)*b", &"a".repeat(4096)));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
