//! Guard tests for the font rules: a font choice must flow through
//! `theme.fonts()`/`theme.typography()` — never a hardcoded constant —
//! every text-drawing call must carry an explicit font, or it silently
//! renders in cosmic-text's hard-coded "Open Sans"/"Noto Sans Mono"
//! fallback (`fonts.rs`'s `set_generic_fallbacks` doc; iced has no runtime
//! default-font setter, so a fontless `text(...)` ignores
//! `fontFamily`/`fontFamilyMono` entirely) — and every
//! weighted font must go through `HyprnuxTheme::font_at_weight` rather than
//! a raw `Font { weight, .. }` literal, or a family missing that weight's
//! face silently renders in a *different family* instead of its own
//! nearest weight (see `fonts::nearest_weight`'s doc). No external
//! tool (ripgrep, ast-grep, …) is assumed to be on the CI machine, so all
//! three checks are plain Rust string scanning over this crate's own
//! `src/`/`examples/` sources, run as an integration test (a separate
//! binary, so this file's own source is never itself scanned).
//!
//! Comment stripping, string masking and the `// font-scan-allow: <reason>`
//! marker are `hyprnux-font-scan`'s (see that crate's doc), shared with
//! hyprnux-settings' guard; this file keeps only this crate's own rules.
//! See `theme.rs`'s `FontFamilies::default`/`set_fonts` and
//! `HyprnuxTheme::font_at_weight`/`tokens::typography::sans` for the
//! markers in active use.
//!
//! **Scope decisions, each documented at its own check:**
//! - `tokens/mod.rs` is treated the same as `tokens/typography.rs`/
//!   `fonts.rs` for check 1 — it only *re-exports* `FONT_SANS`/`FONT_MONO`
//!   under `tokens::`, never uses them, so there's nothing to flag.
//! - Check 2 skips `pick_list(` when it's immediately qualified with `::`
//!   (`primitives::pick_list(...)`, this crate's own popover-based control,
//!   which threads `theme` through internally and resolves its own fonts —
//!   see `theme.fonts().menu`'s use inside `menu_button::menu_panel`). Only
//!   a *bare*, unqualified `pick_list(` — the iced built-in widget this
//!   crate deliberately avoids — would
//!   be caught, exactly the regression this check exists to prevent.
//! - Check 3 skips a `Font {` match that's actually a function signature's
//!   `-> Font {` (its body brace, not a struct literal) — see
//!   `preceded_by_return_arrow`'s doc; otherwise every `fn ... -> Font`
//!   whose body happens to use the word `weight` (which `font_at_weight`/
//!   `text_at_weight`/`sans` all do, being weight-related functions) would
//!   be flagged over its own signature.

use std::fs;
use std::path::{Path, PathBuf};

use hyprnux_font_scan::{
    chain_sets_font, find_matching_close, find_word_matches, is_word_byte, rust_files, ScannedFile,
};

/// Every `.rs` file under `src/` and `examples/` — this test's own file
/// (under `tests/`) is never included.
fn crate_rust_files() -> Vec<PathBuf> {
    rust_files(Path::new(env!("CARGO_MANIFEST_DIR")), &["src", "examples"])
}

/// **CI grep 1.** `FONT_SANS`/`FONT_MONO`/`sans(` — the hardcoded vendored
/// constants and the fixed-weight-at-`FONT_SANS` helper — must stay
/// confined to `tokens/typography.rs` (where they're defined), `fonts.rs`
/// (the runtime family-lookup module) and `tokens/mod.rs` (a pure
/// re-export, see the module doc). Every other call site must resolve a
/// font through `theme.fonts()`/`theme.text_at_weight()` instead, so it
/// follows the user's chosen fonts rather than always drawing DM
/// Sans/JetBrains Mono.
#[test]
fn font_sans_mono_and_sans_fn_confined_to_font_modules() {
    let allowed_files = [
        Path::new("src/tokens/typography.rs"),
        Path::new("src/fonts.rs"),
        Path::new("src/tokens/mod.rs"),
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let needles = ["FONT_SANS", "FONT_MONO", "sans("];

    let mut violations = Vec::new();
    for path in crate_rust_files() {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        if allowed_files.contains(&rel) {
            continue;
        }

        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let scanned = ScannedFile::new(&path, &content);
        for needle in needles {
            for start in find_word_matches(&scanned.masked, needle) {
                if !scanned.is_allowed(start) {
                    violations.push(scanned.report(start, needle));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "FONT_SANS/FONT_MONO/sans( found outside tokens/typography.rs, \
         fonts.rs and tokens/mod.rs, with no `// font-scan-allow:` marker — \
         resolve the font through theme.fonts()/theme.text_at_weight() \
         instead:\n{}",
        violations.join("\n")
    );
}

/// **CI grep 2.** Every `text(`/bare `pick_list(` call and every
/// `Text {`/`CanvasText {` canvas literal must set an explicit font — a
/// `.font(` somewhere in the builder chain, or a `font:` field in the
/// struct literal (checked as "does the field appear anywhere in the
/// braces", since canvas `Text` is built with `..Default::default()`/
/// `..base.clone()` spreads at least as often as it lists every field) —
/// or it silently falls back to cosmic-text's hard-coded "Open Sans" and
/// ignores the user's chosen font entirely (module doc).
#[test]
fn every_text_and_canvas_literal_sets_a_font() {
    let mut violations = Vec::new();

    for path in crate_rust_files() {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let scanned = ScannedFile::new(&path, &content);
        let buf = scanned.masked.as_bytes();

        for needle in ["text(", "pick_list("] {
            for start in find_word_matches(&scanned.masked, needle) {
                if needle == "pick_list(" && start >= 2 && &scanned.masked[start - 2..start] == "::"
                {
                    // This crate's own theme-driven `primitives::pick_list`
                    // — see the module doc's scope decision.
                    continue;
                }
                let open_idx = start + needle.len() - 1;
                let Some(close_idx) = find_matching_close(buf, open_idx) else {
                    continue;
                };
                if scanned.is_allowed(start) {
                    continue;
                }
                if !chain_sets_font(buf, close_idx) {
                    violations.push(scanned.report(start, needle));
                }
            }
        }

        for needle in ["Text {", "CanvasText {"] {
            for start in find_word_matches(&scanned.masked, needle) {
                let open_idx = start + needle.len() - 1;
                let Some(close_idx) = find_matching_close(buf, open_idx) else {
                    continue;
                };
                if scanned.is_allowed(start) {
                    continue;
                }
                let body = &scanned.masked[open_idx..=close_idx];
                if find_word_matches(body, "font:").is_empty() {
                    violations.push(scanned.report(start, needle));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "text(…)/pick_list(…)/Text {{ … }} with no explicit font found — \
         add `.font(theme.fonts().<role>)` (or a `font:` field), or a \
         `// font-scan-allow: <reason>` marker if this one is deliberately \
         fontless:\n{}",
        violations.join("\n")
    );
}

/// Whether the `Font {` match starting at `start` is actually a function
/// signature's `-> Font {` / `-> some::path::Font {` (the return-type
/// arrow, an optional qualifying path, then the function body's opening
/// brace) rather than a struct literal — `HyprnuxTheme::font_at_weight`/
/// `text_at_weight`/`label_font` and `tokens::typography::sans` are all
/// `fn ... -> Font {` or `fn ... -> iced::Font {`, and without this check
/// [`font_weight_literal_confined_to_the_matching_helper`] below would
/// treat every one of those signatures as a literal spanning the
/// function's entire body (and flag it over the unrelated `weight`
/// parameter/argument that function itself happens to use).
fn preceded_by_return_arrow(haystack: &str, start: usize) -> bool {
    let bytes = haystack.as_bytes();
    let mut i = start;
    // Skip back over an optional qualifying path (`iced::`, `crate::theme::`, …)
    // immediately before the match — `is_word_byte`/`find_word_matches` are
    // this file's own helpers, already in scope.
    while i > 0 && (is_word_byte(bytes[i - 1]) || bytes[i - 1] == b':') {
        i -= 1;
    }
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    i >= 2 && &haystack[i - 2..i] == "->"
}

/// **CI grep 3.** Every `Font { … weight … }` struct literal — a raw weight
/// override — must be confined to
/// [`crate::theme::HyprnuxTheme::font_at_weight`] (marked
/// `font-scan-allow` there) and [`crate::tokens::typography::sans`] (the
/// vendored-fallback constant it's built from, also marked). Every other
/// call site must resolve a weighted font through `font_at_weight`/
/// `text_at_weight`/`label_font` instead: handing cosmic-text a `Weight` a
/// family has no face for doesn't snap to the nearest weight *in that
/// family* — it silently substitutes a face from a completely different
/// family (see `fonts::nearest_weight`'s doc for the matching rule
/// that's supposed to run instead).
#[test]
fn font_weight_literal_confined_to_the_matching_helper() {
    let mut violations = Vec::new();

    for path in crate_rust_files() {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let scanned = ScannedFile::new(&path, &content);
        let buf = scanned.masked.as_bytes();

        for start in find_word_matches(&scanned.masked, "Font {") {
            if preceded_by_return_arrow(&scanned.masked, start) {
                // A function signature's `-> Font {`, not a struct literal.
                continue;
            }
            let open_idx = start + "Font {".len() - 1;
            let Some(close_idx) = find_matching_close(buf, open_idx) else {
                continue;
            };
            if scanned.is_allowed(start) {
                continue;
            }
            let body = &scanned.masked[open_idx..=close_idx];
            if !find_word_matches(body, "weight").is_empty() {
                violations.push(scanned.report(start, "Font { weight"));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "raw `Font {{ weight, .. }}`/`Font {{ weight: .., .. }}` literal found \
         outside HyprnuxTheme::font_at_weight/tokens::typography::sans — call \
         `theme.font_at_weight(role, weight)` (or `text_at_weight`/`label_font`) \
         instead, or add a `// font-scan-allow: <reason>` marker if this one is \
         deliberately hardcoded (e.g. no theme in scope):\n{}",
        violations.join("\n")
    );
}

// ---------------------------------------------------------------------
// Scanner self-tests — a few in-test snippets exercising the tricky parts
// (multi-line chains, nested calls, allow markers, the FONT_SANS_NAME
// word-boundary case) independently of any real crate file, so a future
// change to the scanner itself has something faster than the two crate-
// wide tests above to fail against.
// ---------------------------------------------------------------------

fn scan_snippet(src: &str) -> (Vec<String>, Vec<String>) {
    let path = PathBuf::from("<snippet>");
    let scanned = ScannedFile::new(&path, src);
    let buf = scanned.masked.as_bytes();

    let mut sans_violations = Vec::new();
    for needle in ["FONT_SANS", "FONT_MONO", "sans("] {
        for start in find_word_matches(&scanned.masked, needle) {
            if !scanned.is_allowed(start) {
                sans_violations.push(scanned.report(start, needle));
            }
        }
    }

    let mut font_violations = Vec::new();
    for needle in ["text(", "pick_list("] {
        for start in find_word_matches(&scanned.masked, needle) {
            if needle == "pick_list(" && start >= 2 && &scanned.masked[start - 2..start] == "::" {
                continue;
            }
            let open_idx = start + needle.len() - 1;
            let Some(close_idx) = find_matching_close(buf, open_idx) else {
                continue;
            };
            if scanned.is_allowed(start) {
                continue;
            }
            if !chain_sets_font(buf, close_idx) {
                font_violations.push(scanned.report(start, needle));
            }
        }
    }
    for needle in ["Text {", "CanvasText {"] {
        for start in find_word_matches(&scanned.masked, needle) {
            let open_idx = start + needle.len() - 1;
            let Some(close_idx) = find_matching_close(buf, open_idx) else {
                continue;
            };
            if scanned.is_allowed(start) {
                continue;
            }
            let body = &scanned.masked[open_idx..=close_idx];
            if find_word_matches(body, "font:").is_empty() {
                font_violations.push(scanned.report(start, needle));
            }
        }
    }

    (sans_violations, font_violations)
}

#[test]
fn snippet_flags_a_bare_multiline_text_call() {
    let (_, font) =
        scan_snippet("let t = text(some_value.to_string())\n    .size(14.0)\n    .style(x);\n");
    assert_eq!(font.len(), 1, "{font:?}");
}

#[test]
fn snippet_accepts_font_anywhere_in_a_multiline_chain() {
    let (_, font) = scan_snippet(
        "let t = text(value)\n    .size(14.0)\n    .font(theme.fonts().text)\n    .style(x);\n",
    );
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_ignores_a_font_looking_word_inside_a_nested_call() {
    // `.style(with_font(x))` must not satisfy the requirement — only a
    // direct `.font(` link in *this* text's own chain counts.
    let (_, font) = scan_snippet("let t = text(value).style(with_font(x));\n");
    assert_eq!(font.len(), 1, "{font:?}");
}

#[test]
fn snippet_ignores_parens_inside_string_literals() {
    // Without string masking, the `(` in the literal would desync the
    // bracket matcher and either miss the call or misplace its end.
    let (_, font) = scan_snippet("let t = text(\"Custom (100%)\").size(14.0);\n");
    assert_eq!(font.len(), 1, "{font:?}");
}

#[test]
fn snippet_respects_a_same_line_allow_marker() {
    let (_, font) = scan_snippet(
        "let t = text(value).size(14.0); // font-scan-allow: decorative, no theme in scope\n",
    );
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_respects_an_allow_marker_on_the_line_above() {
    let (_, font) = scan_snippet(
        "// font-scan-allow: decorative, no theme in scope\nlet t = text(value).size(14.0);\n",
    );
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_ignores_text_mentioned_in_a_doc_comment() {
    let (_, font) = scan_snippet("/// See `text(value).font(x)` for an example.\n");
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_skips_a_qualified_pick_list_call() {
    let (_, font) = scan_snippet("let p = primitives::pick_list(options, selected, cb, theme);\n");
    assert!(
        font.is_empty(),
        "qualified `::pick_list(` is this crate's own theme-driven control: {font:?}"
    );
}

#[test]
fn snippet_flags_a_bare_pick_list_call() {
    let (_, font) = scan_snippet("let p = pick_list(options, selected, on_select).width(Fill);\n");
    assert_eq!(
        font.len(),
        1,
        "an unqualified pick_list( (the iced widget) still needs a font: {font:?}"
    );
}

#[test]
fn snippet_accepts_a_canvas_text_font_field() {
    let (_, font) =
        scan_snippet("frame.fill_text(Text { content: s, font: FONT_SANS, ..Text::default() });\n");
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_flags_a_canvas_text_with_no_font_field() {
    let (_, font) =
        scan_snippet("frame.fill_text(Text { content: s, color: c, ..Text::default() });\n");
    assert_eq!(font.len(), 1, "{font:?}");
}

#[test]
fn snippet_accepts_a_spread_only_canvas_text_with_an_allow_marker() {
    let (_, font) = scan_snippet(
        "// font-scan-allow: font comes via `..base.clone()`'s spread\nframe.fill_text(Text { color: c, ..base.clone() });\n",
    );
    assert!(font.is_empty(), "{font:?}");
}

#[test]
fn snippet_word_boundary_does_not_confuse_font_sans_name_with_font_sans() {
    let (sans, _) = scan_snippet("pub const FONT_SANS_NAME: &str = \"DM Sans\";\n");
    assert!(
        sans.is_empty(),
        "FONT_SANS_NAME must not match the bare FONT_SANS needle: {sans:?}"
    );
}

#[test]
fn snippet_word_boundary_does_not_confuse_icon_text_with_text() {
    // `icon_text(` must never match the `text(` needle — `_` is a word
    // byte, so there's no boundary between it and `text`.
    let (_, font) = scan_snippet("icon_text(IconName::Check, size).style(ink);\n");
    assert!(
        font.is_empty(),
        "icon_text( must not be treated as a bare text( call: {font:?}"
    );
}

#[test]
fn snippet_word_boundary_still_flags_a_qualified_bare_text_call() {
    let (_, font) = scan_snippet("iced::widget::text(value).size(14.0);\n");
    assert_eq!(font.len(), 1, "{font:?}");
}

// ---------------------------------------------------------------------
// Check 3 self-tests (`Font { weight` confinement).
// ---------------------------------------------------------------------

/// Runs check 3's own scan (not [`scan_snippet`]'s check 1/2 pair) over a
/// snippet.
fn scan_weight_snippet(src: &str) -> Vec<String> {
    let path = PathBuf::from("<snippet>");
    let scanned = ScannedFile::new(&path, src);
    let buf = scanned.masked.as_bytes();

    let mut violations = Vec::new();
    for start in find_word_matches(&scanned.masked, "Font {") {
        if preceded_by_return_arrow(&scanned.masked, start) {
            continue;
        }
        let open_idx = start + "Font {".len() - 1;
        let Some(close_idx) = find_matching_close(buf, open_idx) else {
            continue;
        };
        if scanned.is_allowed(start) {
            continue;
        }
        let body = &scanned.masked[open_idx..=close_idx];
        if !find_word_matches(body, "weight").is_empty() {
            violations.push(scanned.report(start, "Font { weight"));
        }
    }
    violations
}

#[test]
fn snippet_flags_a_raw_font_weight_literal() {
    let violations = scan_weight_snippet(
        "let f = Font {\n    weight: theme.typography().weights.medium,\n    ..theme.fonts().menu\n};\n",
    );
    assert_eq!(violations.len(), 1, "{violations:?}");
}

#[test]
fn snippet_flags_a_raw_font_weight_literal_with_shorthand_field() {
    let violations = scan_weight_snippet("let f = Font {\n    weight,\n    ..base\n};\n");
    assert_eq!(violations.len(), 1, "{violations:?}");
}

#[test]
fn snippet_ignores_a_font_literal_that_never_touches_weight() {
    let violations = scan_weight_snippet(
        "let f = Font {\n    family: Family::Name(x),\n    ..Font::DEFAULT\n};\n",
    );
    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn snippet_respects_an_allow_marker_on_a_font_weight_literal() {
    let violations = scan_weight_snippet(
        "// font-scan-allow: the one sanctioned override\nlet f = Font {\n    weight,\n    ..base\n};\n",
    );
    assert!(violations.is_empty(), "{violations:?}");
}

/// The false-positive this check exists to avoid: `fn ... -> Font {` is a
/// function signature, not a struct literal, even though the function
/// body it opens very likely uses the word `weight` somewhere (it's the
/// whole reason the function exists).
#[test]
fn snippet_ignores_a_function_signature_returning_font() {
    let violations = scan_weight_snippet(
        "pub fn text_at_weight(&self, weight: Weight) -> Font {\n    self.font_at_weight(FontRole::Text, weight)\n}\n",
    );
    assert!(
        violations.is_empty(),
        "`-> Font {{` must not be mistaken for a struct literal: {violations:?}"
    );
}

/// A `Font {` literal that comes right after a function's own `-> Font {`
/// (the canonical `font_at_weight` shape) is still correctly flagged as
/// its own, separate match — the return-arrow exemption only ever applies
/// to the signature's own brace, never to a later one.
#[test]
fn snippet_still_flags_the_bodys_own_literal_after_a_font_returning_signature() {
    let violations = scan_weight_snippet(
        "fn make(weight: Weight) -> Font {\n    Font {\n        weight,\n        ..base\n    }\n}\n",
    );
    assert_eq!(violations.len(), 1, "{violations:?}");
}

/// Canary for the module doc's "String masking" limitation: if this crate
/// ever puts a `//` inside a string literal in code these tests scan, the
/// masking pass (which must run *before* comment-stripping) needs to still
/// be doing its job. This doesn't scan the crate — it just fixes the
/// masking behavior an unrelated future edit could otherwise silently
/// break.
#[test]
fn masking_hides_a_slash_slash_inside_a_string_from_comment_stripping() {
    // String masking must run *before* comment-stripping: the `//` inside
    // the literal is masked away to `xx` first, so the `let v = 5;` that
    // follows on the same line is never mistaken for "after a comment" and
    // blanked out. (Masking itself replaces the string's own contents —
    // `example` included — with `x`, so this checks for what follows the
    // string, not the string's content.)
    let scanned = ScannedFile::new(
        Path::new("<snippet>"),
        "let u = \"https://example\"; let v = 5;\n",
    );
    assert!(
        scanned.masked.contains("let v = 5"),
        "a `//` inside a string must not truncate the rest of the line: {:?}",
        scanned.masked
    );
}
