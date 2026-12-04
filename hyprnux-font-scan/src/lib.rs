//! The source scanner behind the Hyprnux apps' `tests/font_scan_guard.rs`
//! — every text-drawing call must carry an explicit theme font, or it
//! renders in cosmic-text's fallback and ignores the user's fonts. Each app's
//! test keeps its own rules (which calls, which files, which exceptions);
//! this crate is the shared machinery, plain string scanning with no
//! dependency, so no external tool is assumed on the CI machine.
//!
//! **Comment stripping.** Every line is blanked out (replaced with spaces,
//! keeping its length so byte offsets still line up 1:1 with the original
//! file) from its first `//` onward before being scanned for code. This
//! also removes `///`/`//!` doc comments entirely, so a doc comment that
//! merely *mentions* a call in prose is never flagged.
//!
//! **String masking.** Before comment-stripping, every `"..."` string
//! literal's *contents* (not its quotes) are replaced with `x`, character
//! for character — so a literal paren inside a string (`text("(")`) can
//! never confuse the bracket matcher, and a `//` inside a string (a URL) is
//! never mistaken for a comment. A heuristic, not a Rust tokenizer: raw
//! strings (`r"..."`) and multi-line strings aren't special-cased.
//!
//! **Allow marker.** A match whose line, or the line directly above it,
//! carries `// font-scan-allow: <reason>` is exempt ([`ScannedFile::is_allowed`]).

use std::fs;
use std::path::{Path, PathBuf};

/// The comment marker that exempts a match — see the crate doc.
pub const ALLOW_MARKER: &str = "font-scan-allow:";

/// Every `.rs` file under `root`'s `dirs` (e.g. `["src", "examples"]`),
/// sorted. A caller's own `tests/` file is never among them.
pub fn rust_files(root: &Path, dirs: &[&str]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in dirs {
        collect_rs_files(&root.join(dir), &mut files);
    }
    files.sort();
    files
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

pub fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Replaces every `"..."` string literal's *contents* with `x`, preserving
/// length — see the crate doc's "String masking" note. Basic `\"` escapes
/// are honored; nothing else about the line (indentation, brackets outside
/// strings, comment markers `//`) changes.
pub fn mask_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_string = false;
    let mut escape = false;
    for c in line.chars() {
        if in_string {
            if escape {
                escape = false;
                out.push('x');
            } else if c == '\\' {
                escape = true;
                out.push('x');
            } else if c == '"' {
                in_string = false;
                out.push('"');
            } else {
                out.push('x');
            }
        } else if c == '"' {
            in_string = true;
            out.push('"');
        } else {
            out.push(c);
        }
    }
    out
}

/// One file's source, pre-processed once: `masked` is comment-stripped
/// (blanked, not shortened — see the crate doc) and string-masked, the
/// same length as `original`'s matching line, so a byte offset found in
/// `masked` always points at the identical byte in `original`. `original`
/// is kept for allow-marker checks (the marker itself lives in the part
/// `masked` blanks out) and for reporting.
pub struct ScannedFile<'a> {
    path: &'a Path,
    original_lines: Vec<&'a str>,
    /// One comment-stripped, string-masked copy per original line, joined
    /// with `\n` — see [`Self::new`].
    pub masked: String,
    /// Byte offset of each line's start within `masked` (and, since the two
    /// stay the same length line-for-line, within the original file too).
    line_starts: Vec<usize>,
}

impl<'a> ScannedFile<'a> {
    pub fn new(path: &'a Path, original: &'a str) -> Self {
        let original_lines: Vec<&str> = original.lines().collect();
        let mut masked_lines = Vec::with_capacity(original_lines.len());
        for line in &original_lines {
            let mut m = mask_strings(line);
            if let Some(idx) = m.find("//") {
                // Blank from the comment marker onward, keeping length —
                // never truncate, or later byte offsets would drift out of
                // sync with `original`.
                let blank_from = idx;
                m.replace_range(blank_from.., &" ".repeat(m.len() - blank_from));
            }
            masked_lines.push(m);
        }

        let mut line_starts = Vec::with_capacity(masked_lines.len());
        let mut acc = 0usize;
        for m in &masked_lines {
            line_starts.push(acc);
            acc += m.len() + 1; // +1 for the '\n' the join below adds back.
        }
        let masked = masked_lines.join("\n");

        Self {
            path,
            original_lines,
            masked,
            line_starts,
        }
    }

    /// The 1-indexed source line containing byte offset `pos` (into
    /// `masked`, equally valid against the reconstructed original).
    pub fn line_of(&self, pos: usize) -> usize {
        match self.line_starts.binary_search(&pos) {
            Ok(i) => i + 1,
            Err(0) => 1,
            Err(i) => i,
        }
    }

    /// Whether the line containing `pos`, or the line directly above it,
    /// carries `// font-scan-allow: …` — see the crate doc.
    pub fn is_allowed(&self, pos: usize) -> bool {
        let ln = self.line_of(pos);
        let on_line = self
            .original_lines
            .get(ln - 1)
            .is_some_and(|l| l.contains(ALLOW_MARKER));
        let line_above = ln >= 2
            && self
                .original_lines
                .get(ln - 2)
                .is_some_and(|l| l.contains(ALLOW_MARKER));
        on_line || line_above
    }

    pub fn report(&self, pos: usize, what: &str) -> String {
        let ln = self.line_of(pos);
        let text = self
            .original_lines
            .get(ln - 1)
            .map(|l| l.trim())
            .unwrap_or("");
        format!("{}:{ln}: {what} — {text}", self.path.display())
    }
}

/// True when `haystack[start..start+needle.len()]` is a whole-identifier
/// match: the byte immediately before it isn't itself an identifier byte.
/// A needle ending in a delimiter (`(` or `{`) needs no right-hand check —
/// that delimiter can never be part of a longer identifier itself, so
/// checking the byte *after* it (as a bare-identifier needle like
/// `FONT_SANS` must, to reject a match inside `FONT_SANS_NAME`) would test
/// the wrong thing: the first byte of whatever the call's argument or the
/// struct literal's first field happens to be.
pub fn is_word_boundary_match(haystack: &str, start: usize, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let before_ok = start == 0 || !is_word_byte(bytes[start - 1]);
    if needle.ends_with('(') || needle.ends_with('{') {
        return before_ok;
    }
    let end = start + needle.len();
    let after_ok = end >= bytes.len() || !is_word_byte(bytes[end]);
    before_ok && after_ok
}

/// Every non-overlapping whole-identifier match of `needle` in `haystack`.
pub fn find_word_matches(haystack: &str, needle: &str) -> Vec<usize> {
    let mut matches = Vec::new();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(needle) {
        let start = from + rel;
        if is_word_boundary_match(haystack, start, needle) {
            matches.push(start);
        }
        from = start + 1;
    }
    matches
}

/// Finds the byte offset of the bracket matching the one at `open_idx`
/// (which must be `(`, `{` or `[`), tracking *aggregate* nesting depth
/// across all three bracket kinds rather than matching each kind
/// independently. That's safe (not just convenient) precisely because the
/// input is well-formed Rust: any inner bracket pairs are already balanced
/// among themselves, so the first point the running depth returns to zero
/// can only be `open_idx`'s own true partner.
pub fn find_matching_close(buf: &[u8], open_idx: usize) -> Option<usize> {
    if !matches!(buf.get(open_idx), Some(b'(' | b'{' | b'[')) {
        return None;
    }
    let mut depth: i32 = 0;
    for (i, &b) in buf.iter().enumerate().skip(open_idx) {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the call whose own closing paren is
/// at `close_idx` carries a `.font(` anywhere in its trailing builder
/// chain — walking `.method(...)` calls one at a time (each argument list
/// skipped via [`find_matching_close`], so a nested `.style(some_fn(...))`
/// can't be mistaken for a chain link) until the next non-whitespace byte
/// isn't a `.`, meaning the chain — and this expression — has ended.
pub fn chain_sets_font(buf: &[u8], close_idx: usize) -> bool {
    let mut pos = close_idx + 1;
    let n = buf.len();
    // A generous but finite cap: real chains here run under a dozen links;
    // this only guards against a parse gone wrong on malformed input.
    for _ in 0..64 {
        while pos < n && buf[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= n || buf[pos] != b'.' {
            return false;
        }
        pos += 1;
        let id_start = pos;
        while pos < n && is_word_byte(buf[pos]) {
            pos += 1;
        }
        let ident = &buf[id_start..pos];
        while pos < n && buf[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= n || buf[pos] != b'(' {
            return false;
        }
        if ident == b"font" {
            return true;
        }
        match find_matching_close(buf, pos) {
            Some(close) => pos = close + 1,
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scanned(src: &str) -> ScannedFile<'_> {
        ScannedFile::new(Path::new("<snippet>"), src)
    }

    #[test]
    fn strings_and_comments_are_blanked_at_the_same_length() {
        let src = "let a = text(\"(//\"); // text(x)";
        let file = scanned(src);
        assert_eq!(file.masked.len(), src.len());
        assert_eq!(find_word_matches(&file.masked, "text("), [8]);
        assert!(!file.masked.contains("//"));
    }

    #[test]
    fn a_call_chain_is_followed_past_nested_calls_to_its_font() {
        let src = "text(a).size(f(b)).font(x)";
        let file = scanned(src);
        let buf = file.masked.as_bytes();
        let close = find_matching_close(buf, 4).unwrap();
        assert!(chain_sets_font(buf, close));
        let src = "text(a).style(font(b))";
        let file = scanned(src);
        let buf = file.masked.as_bytes();
        assert!(!chain_sets_font(buf, find_matching_close(buf, 4).unwrap()));
    }

    #[test]
    fn whole_words_only_and_the_allow_marker_covers_its_line_and_the_next() {
        assert!(find_word_matches("icon_text(x)", "text(").is_empty());
        assert!(find_word_matches("FONT_SANS_NAME", "FONT_SANS").is_empty());
        let src = "// font-scan-allow: test\ntext(a)\ntext(b)";
        let file = scanned(src);
        let starts = find_word_matches(&file.masked, "text(");
        assert!(file.is_allowed(starts[0]));
        assert!(!file.is_allowed(starts[1]));
        assert_eq!(file.line_of(starts[1]), 3);
    }
}
