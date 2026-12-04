//! Vendored UI fonts: the whole DM Sans family (nine weights, Thin 100 to
//! Black 900, each upright and italic) and JetBrains Mono (Regular),
//! embedded exactly like the Phosphor icon font (`icons::load_phosphor_font`).
//! OFL-licensed; see `assets/fonts/OFL-*.txt`.
//!
//! [`EMBEDDED`] lists every embedded face. An application passes each entry
//! to the application builder's `.font(..)` in a loop, so every face is
//! loaded before the first frame:
//!
//! ```ignore
//! let mut app = iced::application(App::new, App::update, App::view);
//! for face in hyprnux_ui::fonts::EMBEDDED {
//!     app = app.font(face);
//! }
//! ```
//!
//! Also the runtime family-lookup half of the fonts feature:
//! resolving a user-chosen `FontPrefs` family name against iced's global
//! font database ([`family`]) and cataloging what's installed
//! ([`installed_families`]), for `HyprnuxTheme::set_fonts` and
//! `hyprnux-settings`' font picker (G1) respectively.
//!
//! These static instances are generated from the upstream variable fonts
//! (`google/fonts` ships DM Sans and JetBrains Mono as variable-only, with
//! no `static/` directory) by `scripts/gen-dm-sans.py`, which pins DM Sans at
//! `opsz=14` (its "text" optical size) and one weight per face, then gives
//! each clean, uniform family/style name-table entries so font matching
//! behaves exactly like any other static family.
//!
//! **Weight matching.** A static family rarely has a face for
//! every one of the 9 CSS weight keywords — DejaVu Serif, for instance,
//! only ships Book (400) and Bold (700). Asking cosmic-text to shape text
//! at a weight a family has no face for doesn't snap to the nearest weight
//! *in that family*: it silently substitutes a face from a completely
//! different family instead (whichever one the backend's own family
//! fallback list turns up next), which is how a Medium/SemiBold label
//! quietly renders in DM Sans while Regular text next to it correctly
//! switches to the user's chosen font. [`available_weights`] records which
//! weights a resolved family actually has (queried by
//! `theme::HyprnuxTheme::set_fonts`, right after [`family`] resolves the
//! name, and cached on the theme — never from `view()`, same discipline as
//! `family` itself), and [`nearest_weight`] picks the closest one to a
//! request, so every weighted font this crate builds
//! (`theme::HyprnuxTheme::font_at_weight` and everything built on top of
//! it — `text_at_weight`, `label_font`) stays in the requested family.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use iced::advanced::graphics::text::{cosmic_text::fontdb, font_system};
use iced::font::Weight;
use iced::{Font, Task};

/// DM Sans Thin (100), embedded at compile time.
pub const DM_SANS_THIN: &[u8] = include_bytes!("../assets/fonts/DMSans-Thin.ttf");
/// DM Sans ExtraLight (200), embedded at compile time.
pub const DM_SANS_EXTRALIGHT: &[u8] = include_bytes!("../assets/fonts/DMSans-ExtraLight.ttf");
/// DM Sans Light (300), embedded at compile time.
pub const DM_SANS_LIGHT: &[u8] = include_bytes!("../assets/fonts/DMSans-Light.ttf");
/// DM Sans Regular (400), embedded at compile time.
pub const DM_SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/DMSans-Regular.ttf");
/// DM Sans Medium (500), embedded at compile time.
pub const DM_SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/DMSans-Medium.ttf");
/// DM Sans SemiBold (600), embedded at compile time.
pub const DM_SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/DMSans-SemiBold.ttf");
/// DM Sans Bold (700), embedded at compile time.
pub const DM_SANS_BOLD: &[u8] = include_bytes!("../assets/fonts/DMSans-Bold.ttf");
/// DM Sans ExtraBold (800), embedded at compile time.
pub const DM_SANS_EXTRABOLD: &[u8] = include_bytes!("../assets/fonts/DMSans-ExtraBold.ttf");
/// DM Sans Black (900), embedded at compile time.
pub const DM_SANS_BLACK: &[u8] = include_bytes!("../assets/fonts/DMSans-Black.ttf");
/// DM Sans Thin Italic (100), embedded at compile time.
pub const DM_SANS_THIN_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-ThinItalic.ttf");
/// DM Sans ExtraLight Italic (200), embedded at compile time.
pub const DM_SANS_EXTRALIGHT_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/DMSans-ExtraLightItalic.ttf");
/// DM Sans Light Italic (300), embedded at compile time.
pub const DM_SANS_LIGHT_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-LightItalic.ttf");
/// DM Sans Italic (400), embedded at compile time.
pub const DM_SANS_REGULAR_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-Italic.ttf");
/// DM Sans Medium Italic (500), embedded at compile time.
pub const DM_SANS_MEDIUM_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-MediumItalic.ttf");
/// DM Sans SemiBold Italic (600), embedded at compile time.
pub const DM_SANS_SEMIBOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/DMSans-SemiBoldItalic.ttf");
/// DM Sans Bold Italic (700), embedded at compile time.
pub const DM_SANS_BOLD_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-BoldItalic.ttf");
/// DM Sans ExtraBold Italic (800), embedded at compile time.
pub const DM_SANS_EXTRABOLD_ITALIC: &[u8] =
    include_bytes!("../assets/fonts/DMSans-ExtraBoldItalic.ttf");
/// DM Sans Black Italic (900), embedded at compile time.
pub const DM_SANS_BLACK_ITALIC: &[u8] = include_bytes!("../assets/fonts/DMSans-BlackItalic.ttf");
/// JetBrains Mono Regular (400), embedded at compile time.
pub const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");

/// Every embedded face: the eighteen DM Sans faces (nine weights, upright
/// then italic) and JetBrains Mono Regular. Pass each entry to the
/// application builder's `.font(..)` (see the module doc) and
/// [`load_fonts`] loads the same list.
pub const EMBEDDED: [&[u8]; 19] = [
    DM_SANS_THIN,
    DM_SANS_EXTRALIGHT,
    DM_SANS_LIGHT,
    DM_SANS_REGULAR,
    DM_SANS_MEDIUM,
    DM_SANS_SEMIBOLD,
    DM_SANS_BOLD,
    DM_SANS_EXTRABOLD,
    DM_SANS_BLACK,
    DM_SANS_THIN_ITALIC,
    DM_SANS_EXTRALIGHT_ITALIC,
    DM_SANS_LIGHT_ITALIC,
    DM_SANS_REGULAR_ITALIC,
    DM_SANS_MEDIUM_ITALIC,
    DM_SANS_SEMIBOLD_ITALIC,
    DM_SANS_BOLD_ITALIC,
    DM_SANS_EXTRABOLD_ITALIC,
    DM_SANS_BLACK_ITALIC,
    JETBRAINS_MONO_REGULAR,
];

/// Loads every entry of [`EMBEDDED`] into iced's font system in one batched
/// task, a mirror of `icons::load_phosphor_font()`'s `Task<font::Error>`
/// pattern.
///
/// Prefer passing each entry of [`EMBEDDED`] to the application builder's
/// `.font(..)` (as hyprnux-settings, the showcase and `hyprnux-assistant`'s
/// `iced_layershell` builder do): it loads them before the first frame,
/// where this task lands a few frames in (see `icons::load_phosphor_font`'s
/// doc for what that costs).
pub fn load_fonts() -> Task<Result<(), iced::font::Error>> {
    Task::batch(EMBEDDED.into_iter().map(iced::font::load))
}

/// Interns every distinct family name this crate has ever resolved, once,
/// as a leaked `&'static str` — `iced::Font::with_name` is a `const fn`
/// over `&'static str` (there's no owned-`String` `Font` constructor), so a
/// runtime-chosen name has to be leaked to back one. Memory is bounded by
/// the number of *distinct* family names ever chosen in the process's
/// lifetime (a handful — every user picks from the same installed-fonts
/// catalog), never by how many times [`family`] is called.
fn intern(name: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let table = NAMES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut table = table
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = table.get(name) {
        return existing;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    table.insert(name.to_owned(), leaked);
    leaked
}

/// Resolves `name` against iced's global font database: `Some(Font::with_name(..))`
/// when at least one installed face lists `name` as one of its family
/// names, `None` for an empty/blank string or a family nothing on the
/// system provides.
///
/// **Update/apply-time only — never call this from `view()`.** It takes
/// the font system's *write* lock (`FontSystem::raw` is `&mut self`, since
/// iced's own `font_system()` only exposes a `RwLock`), so calling it every
/// frame would serialize against text shaping happening anywhere else in
/// the app. [`crate::theme::HyprnuxTheme::set_fonts`] is this crate's one
/// caller, itself only reached from `apply_appearance` (once per
/// preferences reload, not per frame).
pub fn family(name: &str) -> Option<Font> {
    if name.trim().is_empty() {
        return None;
    }
    let mut system = font_system()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let installed = system
        .raw()
        .db_mut()
        .faces()
        .any(|face| face.families.iter().any(|(family, _lang)| family == name));
    if !installed {
        return None;
    }
    Some(Font::with_name(intern(name)))
}

/// A CSS weight keyword as its plain numeric class (`100..=900`, steps of
/// 100) — the same table `iced_graphics::text::to_weight` uses to talk to
/// cosmic-text, duplicated here since that one's private. Every comparison
/// in [`nearest_weight`] happens in this space.
fn weight_value(weight: Weight) -> u16 {
    match weight {
        Weight::Thin => 100,
        Weight::ExtraLight => 200,
        Weight::Light => 300,
        Weight::Normal => 400,
        Weight::Medium => 500,
        Weight::Semibold => 600,
        Weight::Bold => 700,
        Weight::ExtraBold => 800,
        Weight::Black => 900,
    }
}

/// The inverse of [`weight_value`]. Only ever called with a value that came
/// out of `weight_value` (or [`snap_weight`]) in the first place, so the
/// trailing `_ => Weight::Black` is unreachable in practice, not a real
/// "unknown weight" case — kept as a safe default rather than a `panic!`
/// since a `u16` isn't a closed type the compiler can check exhaustively.
fn weight_from_value(value: u16) -> Weight {
    match value {
        100 => Weight::Thin,
        200 => Weight::ExtraLight,
        300 => Weight::Light,
        400 => Weight::Normal,
        500 => Weight::Medium,
        600 => Weight::Semibold,
        700 => Weight::Bold,
        800 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// Snaps a face's raw `fontdb` weight (its OS/2 `usWeightClass`, in
/// principle any value `1..=1000`) to the nearest of the 9 CSS keyword
/// weights [`iced::font::Weight`] actually represents — every static face
/// this crate has ever seen already sits exactly on that ladder, but a
/// stray non-round value (a hand-tuned face, or a variable font's default
/// instance) still lands on the nearest rung instead of being dropped.
fn snap_weight(weight: fontdb::Weight) -> Weight {
    let raw = f32::from(weight.0.clamp(100, 900));
    let snapped = ((raw / 100.0).round() as u16 * 100).clamp(100, 900);
    weight_from_value(snapped)
}

/// Every distinct weight at least one installed face lists `name` as a
/// family for, snapped via [`snap_weight`], sorted ascending — what
/// [`nearest_weight`] matches a request against instead of handing
/// cosmic-text a weight the family doesn't have (see this module's own doc,
/// "Weight matching"). Empty for a blank `name` or one nothing
/// installed provides — mirrors [`family`]'s own not-found case, but as an
/// empty `Vec` rather than `None`: [`nearest_weight`]'s empty-list case
/// already means exactly "unknown, degrade to request as is".
///
/// **Update/apply-time only — never call this from `view()`.** Same lock
/// discipline as [`family`] (its one caller,
/// [`crate::theme::HyprnuxTheme::set_fonts`], calls this right after
/// resolving each role's family, so a later apply — after
/// [`load_fonts`]'s `Task` finishes loading the vendored statics, which can
/// arrive after the theme's first `set_fonts` — recomputes this fresh
/// rather than freezing "no weights recorded yet" forever).
pub fn available_weights(name: &str) -> Vec<Weight> {
    if name.trim().is_empty() {
        return Vec::new();
    }
    let mut system = font_system()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut seen: HashSet<Weight> = HashSet::new();
    for face in system.raw().db_mut().faces() {
        if face.families.iter().any(|(family, _lang)| family == name) {
            seen.insert(snap_weight(face.weight));
        }
    }
    let mut weights: Vec<Weight> = seen.into_iter().collect();
    weights.sort_by_key(|w| weight_value(*w));
    weights
}

/// Picks the nearest weight to `desired` among `available`'s distinct
/// weights — the CSS Fonts Level 4 §5.2 font-weight matching algorithm,
/// restricted to the weight axis (this crate only ever substitutes a
/// different weight *within* an already-resolved family, never a different
/// width/slant):
///
/// - An exact match, if `available` has one.
/// - Desired `400..=500`: the nearest weight strictly above it, up to and
///   including `500`; failing that, the nearest weight below it; failing
///   that, the nearest weight above `500`.
/// - Desired below `400`: the nearest weight below it; failing that, the
///   nearest weight above it.
/// - Desired above `500`: the nearest weight above it; failing that, the
///   nearest weight below it.
///
/// `available` empty degrades to "request as is" (`desired` unchanged) —
/// see [`available_weights`]'s doc for why an empty list means "unknown",
/// not "this family has no faces at all".
///
/// Worked examples (the DejaVu Serif case this exists for — Book/400 and
/// Bold/700, no Medium): `nearest_weight(Weight::Medium, &[Normal, Bold])`
/// (desired 500) returns `Weight::Normal` (400); `nearest_weight(Weight::
/// Semibold, &[Normal, Bold])` (desired 600) returns `Weight::Bold` (700);
/// `nearest_weight(Weight::Light, &[Normal, Bold])` (desired 300) returns
/// `Weight::Normal` (400).
pub fn nearest_weight(desired: Weight, available: &[Weight]) -> Weight {
    if available.is_empty() || available.contains(&desired) {
        return desired;
    }

    let d = weight_value(desired);
    let mut values: Vec<u16> = available.iter().copied().map(weight_value).collect();
    values.sort_unstable();
    values.dedup();

    let above = |from: u16| values.iter().copied().filter(|&v| v > from).min();
    let above_capped = |from: u16, cap: u16| {
        values
            .iter()
            .copied()
            .filter(|&v| v > from && v <= cap)
            .min()
    };
    let below = |from: u16| values.iter().copied().filter(|&v| v < from).max();

    let matched = if (400..=500).contains(&d) {
        above_capped(d, 500)
            .or_else(|| below(d))
            .or_else(|| above(500))
    } else if d < 400 {
        below(d).or_else(|| above(d))
    } else {
        above(d).or_else(|| below(d))
    };

    matched.map(weight_from_value).unwrap_or(desired)
}

/// Remaps cosmic-text's hard-coded generic `sans-serif`/`monospace`
/// families (`"Open Sans"`/`"Noto Sans Mono"` by default — no Hyprnux app
/// sets iced's `default_font`) to the resolved text/mono families. A safety
/// net for third-party code and any bare `Font::DEFAULT` text this crate
/// hasn't yet given an explicit font, **not a substitute** for giving every
/// text an explicit font: iced's own
/// paragraph/text caches are keyed by `Font`, which this doesn't change, so
/// already-shaped text only picks up the remap on its next re-shape (a
/// size/content change or a widget rebuild).
///
/// Called by [`crate::theme::HyprnuxTheme::set_fonts`]; not exposed as a
/// public API of its own since it only ever makes sense paired with a
/// `set_fonts` call.
pub(crate) fn set_generic_fallbacks(sans: &str, mono: &str) {
    let mut system = font_system()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let db = system.raw().db_mut();
    db.set_sans_serif_family(sans);
    db.set_monospace_family(mono);
}

/// One installed font family, as reported by [`installed_families`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyInfo {
    /// The family's primary name (fontdb's first-listed name — "always
    /// English US, unless it's missing from the font").
    pub name: String,
    /// Whether every face under this family name reports itself
    /// monospaced (fontdb's own per-face flag).
    pub monospace: bool,
}

/// What a family must be able to draw for [`installed_families`] to list
/// it.
pub struct FamilyQuery<'a> {
    /// Sample text (or just a bag of characters) every returned family's
    /// first face must have a glyph for — drops symbol/icon/other-script-only
    /// faces from the catalog. `hyprnux-settings` passes a locale-appropriate
    /// sample (`settings.fontCatalog.coverage`).
    pub covers: &'a str,
}

/// Lists every distinct installed family able to draw every character of
/// `query.covers`, deduplicated by primary family name and sorted
/// case-insensitively — the catalog `hyprnux-settings`' font picker (G1)
/// builds its "Text font"/"Fixed-width font"/etc. option lists from.
///
/// Takes the font system's write lock only long enough to copy each face's
/// `(name, monospaced, source, index)` — a coverage check via
/// [`ttf_parser`] (fontdb re-exports only `Language`/`Stretch` from it, not
/// `Face`/`glyph_index`, hence the direct dependency) then runs *outside*
/// that lock, straight off each face's own `Source` bytes. Scanning the
/// ~800 faces a typical desktop ships would otherwise stall text shaping
/// anywhere else in the app for as long as the scan takes; call this once,
/// off the UI thread, at startup (and again only if the UI language
/// changes — see `hyprnux-settings`' `FontCatalog`), never from `view()`.
pub fn installed_families(query: &FamilyQuery<'_>) -> Vec<FamilyInfo> {
    struct Snapshot {
        name: String,
        monospaced: bool,
        source: fontdb::Source,
        index: u32,
    }

    let snapshots: Vec<Snapshot> = {
        let mut system = font_system()
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        system
            .raw()
            .db_mut()
            .faces()
            .filter_map(|face| {
                let name = face.families.first()?.0.clone();
                Some(Snapshot {
                    name,
                    monospaced: face.monospaced,
                    source: face.source.clone(),
                    index: face.index,
                })
            })
            .collect()
    };

    let covers: Vec<char> = query.covers.chars().collect();
    let mut seen: HashMap<String, bool> = HashMap::new();

    for snapshot in snapshots {
        if seen.contains_key(&snapshot.name) {
            continue;
        }
        let Some(bytes) = read_source(&snapshot.source) else {
            continue;
        };
        let Ok(face) = ttf_parser::Face::parse(&bytes, snapshot.index) else {
            continue;
        };
        let covers_all = covers.iter().all(|ch| face.glyph_index(*ch).is_some());
        if covers_all {
            seen.insert(snapshot.name, snapshot.monospaced);
        }
    }

    let mut families: Vec<FamilyInfo> = seen
        .into_iter()
        .map(|(name, monospace)| FamilyInfo { name, monospace })
        .collect();
    families.sort_by_key(|f| f.name.to_lowercase());
    families
}

/// Reads a fontdb [`fontdb::Source`]'s raw bytes.
/// `fontdb::Source::with_data` isn't public, so this mirrors its two
/// `std`-enabled variants (fontdb's `fs`/`memmap` features, both on
/// transitively via `cosmic-text`) — called outside the font-system lock,
/// see [`installed_families`]'s doc.
fn read_source(source: &fontdb::Source) -> Option<Cow<'static, [u8]>> {
    use fontdb::Source;
    match source {
        Source::Binary(data) => Some(Cow::Owned(data.as_ref().as_ref().to_vec())),
        Source::File(path) => std::fs::read(path).ok().map(Cow::Owned),
        Source::SharedFile(_, data) => Some(Cow::Owned(data.as_ref().as_ref().to_vec())),
    }
}

/// Loads the vendored DM Sans faces into iced's global font system
/// synchronously, what [`load_fonts`]'s `Task` does in a running app. Tests
/// share one font system, so a test that measures text calls this first:
/// otherwise a measure taken before another test loads DM Sans and one
/// taken after differ. Safe to repeat: iced skips bytes it has already
/// loaded.
#[cfg(test)]
pub(crate) fn load_vendored_for_tests() {
    let mut system = font_system()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for bytes in [DM_SANS_REGULAR, DM_SANS_MEDIUM, DM_SANS_SEMIBOLD] {
        system.load_font(std::borrow::Cow::Borrowed(bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blank/whitespace-only name is never "installed", so [`family`]
    /// degrades to `None` without even touching the font-system lock's
    /// contents — matches `FontPrefs`' `""`-means-"same as text" contract
    /// at this layer.
    #[test]
    fn family_rejects_blank_names() {
        assert!(family("").is_none());
        assert!(family("   ").is_none());
    }

    /// A name nothing on the (test-runner) system provides resolves to
    /// `None` — this crate's own vendored fonts aren't loaded into the
    /// global font system by this test (that needs `load_fonts()`'s
    /// `Task`, an application-startup path), so even `"DM Sans"` itself
    /// isn't guaranteed to be found here; the point of this test is purely
    /// the not-found path.
    #[test]
    fn family_rejects_a_name_nothing_provides() {
        assert!(family("Definitely Not An Installed Family Name 12345").is_none());
    }

    /// Interning the same name twice returns the exact same `'static`
    /// pointer (not just an equal string) — the property `Font::with_name`
    /// actually needs (a stable address for the const-fn'd `Font`), and
    /// what keeps memory bounded by distinct names rather than call count.
    #[test]
    fn intern_returns_the_same_pointer_for_the_same_name() {
        let a = intern("Some Test Family Name");
        let b = intern("Some Test Family Name");
        assert_eq!(a.as_ptr(), b.as_ptr());
    }

    /// Two different names intern to two different leaked strings, each
    /// still readable back correctly.
    #[test]
    fn intern_is_distinct_per_name() {
        let a = intern("Test Family One");
        let b = intern("Test Family Two");
        assert_ne!(a.as_ptr(), b.as_ptr());
        assert_eq!(a, "Test Family One");
        assert_eq!(b, "Test Family Two");
    }

    /// An empty coverage query matches every face (the `all()` over zero
    /// characters is vacuously true), so this at minimum exercises the
    /// whole scan-and-parse path without a GPU or a real window — whatever
    /// the test runner's own font database happens to hold, this must not
    /// panic and must dedupe by name.
    #[test]
    fn installed_families_does_not_panic_with_empty_coverage() {
        let families = installed_families(&FamilyQuery { covers: "" });
        let mut names: Vec<&str> = families.iter().map(|f| f.name.as_str()).collect();
        let before_dedup = names.len();
        names.sort();
        names.dedup();
        assert_eq!(
            names.len(),
            before_dedup,
            "installed_families must dedupe by name"
        );
    }

    /// The embedded DM Sans faces, loaded into a fresh database (not the
    /// shared font system, so nothing another test loads can leak in), make
    /// exactly the nine weights 100..=900 in both the normal and italic
    /// styles, and no other "DM Sans" face.
    #[test]
    fn embedded_dm_sans_is_the_whole_family() {
        let mut db = fontdb::Database::new();
        for bytes in EMBEDDED {
            db.load_font_data(bytes.to_vec());
        }
        let mut faces: Vec<(u16, fontdb::Style)> = db
            .faces()
            .filter(|face| face.families.iter().any(|(family, _)| family == "DM Sans"))
            .map(|face| (face.weight.0, face.style))
            .collect();
        faces.sort_by_key(|(weight, style)| (*weight, *style as u8));

        let expected: Vec<(u16, fontdb::Style)> = (1..=9u16)
            .flat_map(|step| {
                [fontdb::Style::Normal, fontdb::Style::Italic].map(|style| (step * 100, style))
            })
            .collect();
        assert_eq!(faces, expected);
        assert_eq!(
            db.faces().count(),
            19,
            "the eighteen DM Sans faces plus JetBrains Mono Regular"
        );
    }

    // -- nearest_weight --

    /// An exact match is always used as-is, whatever else is available.
    #[test]
    fn nearest_weight_returns_an_exact_match() {
        assert_eq!(
            nearest_weight(
                Weight::Medium,
                &[Weight::Normal, Weight::Medium, Weight::Bold]
            ),
            Weight::Medium
        );
    }

    /// An empty (unknown) weight list degrades to "request as is" — see
    /// [`available_weights`]'s doc for why empty means "unknown", not "no
    /// faces at all".
    #[test]
    fn nearest_weight_with_no_known_weights_returns_the_request_unchanged() {
        assert_eq!(nearest_weight(Weight::Semibold, &[]), Weight::Semibold);
    }

    /// The DejaVu Serif case this weight matching exists for: only Book (400) and
    /// Bold (700) installed, no Medium.
    #[test]
    fn nearest_weight_on_book_and_bold_only() {
        let available = [Weight::Normal, Weight::Bold];
        // 500 (Medium): in 400..=500, ascending-capped-at-500 finds
        // nothing above 500 itself, so it falls back to descending -> 400.
        assert_eq!(nearest_weight(Weight::Medium, &available), Weight::Normal);
        // 600 (Semibold): above 500, ascending finds 700.
        assert_eq!(nearest_weight(Weight::Semibold, &available), Weight::Bold);
        // 300 (Light): below 400, nothing below it, ascending finds 400.
        assert_eq!(nearest_weight(Weight::Light, &available), Weight::Normal);
    }

    /// Desired weight 400 (in the 400..=500 band): the ascending-capped
    /// branch checks *up to and including* 500 first.
    #[test]
    fn nearest_weight_at_400_prefers_500_over_lower_or_higher() {
        let available = [Weight::Medium, Weight::ExtraBold];
        assert_eq!(nearest_weight(Weight::Normal, &available), Weight::Medium);
    }

    /// Desired weight 400 with nothing between it and 500: falls through to
    /// the descending branch (nothing below 400 either, here), then the
    /// "above 500" branch.
    #[test]
    fn nearest_weight_at_400_falls_through_to_above_500() {
        let available = [Weight::Bold];
        assert_eq!(nearest_weight(Weight::Normal, &available), Weight::Bold);
    }

    /// Below 400 with only a lighter weight available: the descending
    /// branch finds it directly.
    #[test]
    fn nearest_weight_below_400_prefers_a_lighter_weight() {
        let available = [Weight::Thin, Weight::Black];
        assert_eq!(nearest_weight(Weight::Light, &available), Weight::Thin);
    }

    /// Above 500 with only a lighter weight available: the ascending branch
    /// finds nothing, so it falls back to descending.
    #[test]
    fn nearest_weight_above_500_falls_back_to_a_lighter_weight() {
        let available = [Weight::Normal];
        assert_eq!(nearest_weight(Weight::Black, &available), Weight::Normal);
    }

    /// A blank name never touches the font-system lock's contents, exactly
    /// like [`family`]'s own blank-name case.
    #[test]
    fn available_weights_rejects_blank_names() {
        assert!(available_weights("").is_empty());
        assert!(available_weights("   ").is_empty());
    }

    /// A name nothing on this (test-runner) system provides has no weights
    /// — same not-found convention as [`family`].
    #[test]
    fn available_weights_is_empty_for_an_unknown_family() {
        assert!(available_weights("Definitely Not An Installed Family Name 12345").is_empty());
    }

    /// The end-to-end wiring: a real family installed on
    /// this machine with no Medium face (DejaVu Serif ships Book/400 and
    /// Bold/700 only, per `fc-list 'DejaVu Serif' style`)
    /// resolves a Medium request to 400, not to some other family. Skipped
    /// rather than failed when DejaVu Serif isn't installed (CI machines
    /// vary) — [`nearest_weight`]'s own tests above cover the matching
    /// logic independently of any real font system.
    #[test]
    fn available_weights_and_nearest_weight_together_on_a_real_family() {
        let Some(_) = family("DejaVu Serif") else {
            eprintln!("skipping: DejaVu Serif not installed on this machine");
            return;
        };
        let weights = available_weights("DejaVu Serif");
        assert!(
            !weights.is_empty(),
            "DejaVu Serif resolved as a family but reported no weights"
        );
        assert!(
            !weights.contains(&Weight::Medium),
            "this test's premise is that DejaVu Serif has no Medium face; \
             if it now does, the fixture assumption needs updating: {weights:?}"
        );
        assert_eq!(nearest_weight(Weight::Medium, &weights), Weight::Normal);
    }

    /// Performance measurement for `components::option_picker`: shaping
    /// 80–170 rows, each in a different face, on first open costs latency
    /// and memory, so this logs the real `installed_families` timing on
    /// this machine. Ignored
    /// by default (a timing number isn't a pass/fail assertion, and this
    /// machine's exact font count is environment-dependent) — run with
    /// `cargo test --lib fonts::tests::measure -- --ignored --nocapture`.
    /// This covers the *catalog-building* half of the picker's cost
    /// (`installed_families`'s own face scan + per-face cmap parse); the
    /// *shaping* half is architecturally bounded instead — see
    /// `components::option_picker`'s own module doc ("Performance") for why
    /// its row list only ever calls `frame.fill_text` on rows inside the
    /// viewport, so a 170-row catalog costs the same first-open shaping
    /// latency as an 8-row one.
    #[test]
    #[ignore]
    fn measure_installed_families_cost_on_this_machine() {
        let start = std::time::Instant::now();
        let families = installed_families(&FamilyQuery { covers: "AaBbZz" });
        let elapsed = start.elapsed();
        let monospace = families.iter().filter(|f| f.monospace).count();
        eprintln!(
            "installed_families({{covers: \"AaBbZz\"}}): {} families ({} monospace) in {:?}",
            families.len(),
            monospace,
            elapsed
        );
    }
}
