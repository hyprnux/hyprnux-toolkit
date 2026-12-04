//! Five-tier `appearance.json` cascade — the desktop-wide appearance store:
//! accent color and desktop appearance are a **Hyprnux** setting under
//! `~/.config/hyprnux/`, not a shell one. `hyprnux-shell`'s own config
//! cascade (`hyprnux-shell/config.json`'s `designSystem`/`appearance`
//! objects and its `hyprglass.sync` switches) is read as a **legacy** source, so a value set there keeps
//! applying.
//!
//! ## Tiers, highest precedence first
//!
//! 1. **new user** — `user_path()` (`$XDG_CONFIG_HOME/hyprnux/appearance.json`)
//! 2. **legacy user** — `legacy_user_path()` (`$XDG_CONFIG_HOME/hyprnux-shell/config.json`),
//!    key-mapped: its `designSystem.*` object, prefix dropped, overlaid with
//!    `appearance.accentColor`/`appearance.fontFamily`/`appearance.fontFamilyMono`
//!    (same names, different location) and each boolean
//!    `hyprglass.sync.<use>` as `glass.usage.<use>` (see
//!    `docs/appearance-schema.md`'s name-mapping table)
//! 3. **new system** — `system_path()` (`/etc/hyprnux/appearance.json`)
//! 4. **legacy system** — `legacy_system_path()` (`/etc/hyprnux-shell/config.json`), same mapping as 2
//! 5. **default** — `default_value()`: the embedded
//!    [`EMBEDDED_DEFAULT_APPEARANCE`], deep-merged with
//!    `/usr/share/hyprnux/appearance.json` when present, so a key the
//!    installed file doesn't have yet keeps its embedded default — the
//!    embedded file is the canonical source of truth and must equal
//!    [`Appearance::default`] (`appearance::tests::default_matches_embedded_default_json`
//!    guards the two from drifting apart).
//!
//! Merging is **leaf-level** and **deep** (an override sets just the leaves
//! it mentions, every sibling leaf falls through to the next tier); a JSON
//! array is itself a leaf — replaced whole, never concatenated or
//! index-merged.
//!
//! ## Tombstones
//!
//! A JSON `null` anywhere in the **new-user** tier only is a tombstone, not
//! a value: it skips the legacy-user tier for that leaf/subtree and
//! resolution continues as if the new-user tier had never mentioned that
//! key at all — new system → legacy system → default. This is what lets a
//! user go back to "whatever the system/default says" for one field
//! without needing to know (or clear) whatever the legacy shell config
//! still has set for it. [`remove_user_value`] is the writer for this.
//! `null` in any other tier is not treated specially — an unusual value to
//! hand-write there, but not a tombstone.
//!
//! ## Writers
//!
//! **Neither this crate nor `hyprnux-ui` calls [`set_user_value`]/[`remove_user_value`] itself.**
//! They are the tested API `hyprnux-settings`' appearance store calls to
//! write the user file; the shell writes the same file through its own
//! `DesktopAppearance.set()`: one key per call, then a debounced flush
//! re-reads the file and writes only the pending keys, atomically. While
//! that file doesn't exist, every read here degrades gracefully to the
//! legacy sources. Nothing writes the keys this cascade reads from the
//! legacy user file (`designSystem.*`, `appearance.accentColor`/
//! `fontFamily`/`fontFamilyMono`, and `hyprglass.sync.*`); the shell and
//! Settings still write their own sections of it.
//!
//! With no home folder known (no usable `XDG_CONFIG_HOME`, no `$HOME`, no
//! passwd home) the user tiers have no place: the cascade reads the system
//! tiers and the default only, and the user writers refuse with
//! [`std::io::ErrorKind::NotFound`] rather than pick a shared folder
//! (`/tmp`) another account could have prepared.
//!
//! Every read here tolerates a missing file, a missing key, or a malformed
//! one: a field that fails to deserialize degrades to the embedded default
//! for *that field only* (never a panic, never a propagated error, and
//! never silent — see [`deserialize_tolerant`]); there is no good UI to
//! show a config-parse error from a passively-watched background reload,
//! so a warning to stderr is the most this module does.
//!
//! ## System-tier edits
//!
//! `hyprnux-settings` also owns an **elevated** writer for the new-system
//! tier ([`system_path`], `/etc/hyprnux/appearance.json`) — its own pkexec
//! path (fixed script, argv, content on stdin, mktemp + atomic `mv`) does
//! the actual privilege escalation and the disk write. This module never
//! elevates and never writes `/etc` itself; it only provides the same kind
//! of pure, tested helpers [`set_user_value`]/[`remove_user_value`] are
//! built from, one tier down:
//!
//! - [`with_value`] — the shared read-modify-write both the new-user
//!   writers above and Settings' elevated new-system writer use for their
//!   in-memory half; only the surrounding I/O (which file, and — for
//!   `/etc` — the pkexec elevation) differs.
//! - [`system_reset`] — `with_value(doc, key, Value::Null)`: writes a
//!   tombstone into the new-system tier, so a [`legacy_system_path`] value
//!   underneath it can't reappear — same reasoning as
//!   [`remove_user_value`], one tier down.
//! - [`system_effective_value`] — what Settings shows for an elevated
//!   control: the resolution **without** the two user tiers (new system →
//!   legacy system → default only), so a control reflects what this
//!   machine's system tier resolves to rather than being masked by
//!   whatever the current account's own user tiers happen to override.
//!   Built from the same tier-merge helper [`effective_value`] uses (see
//!   `merge_with_tombstone_tier`), so the two resolutions can't drift
//!   apart: a tombstone written into the new-system tier skips exactly the
//!   legacy-system tier beneath it, the same one-tier-down skip
//!   [`effective_value`]'s new-user tombstones already apply against
//!   legacy-user.
//! - [`merge_system_tiers`] — [`system_effective_value`]'s own algorithm
//!   as a pure `(new_etc, legacy_etc, default) -> Value` function taking
//!   data instead of reading real files: a caller that redirects the system
//!   files (`hyprnux-settings`' debug QA mode, this module's own vector
//!   test) needs the exact cascade rules — the tombstone skip included —
//!   without reimplementing them. `system_effective_value` is defined in
//!   terms of it.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{Appearance, FontSizes, ThemeSchedule};
use crate::glass::{GlassUsage, LooksConfig};

/// `appearance.json`'s default value, as JSON text — the base of the
/// default tier, under `/usr/share/hyprnux/appearance.json` when one is
/// installed. Kept as a literal file (rather than
/// `serde_json::to_value(Appearance::default())`) so the on-disk shape
/// stays the single reference for what this tier looks like; see this
/// module's doc for the guard test.
const EMBEDDED_DEFAULT_APPEARANCE: &str = include_str!("default.json");

/// Distro/site-wide override of the default tier, installed by a package —
/// e.g. an edition that ships a different accent color out of the box.
/// Optional: most systems have no such file. [`default_value`] merges it
/// onto [`EMBEDDED_DEFAULT_APPEARANCE`] key by key, and ignores it when
/// it's absent or malformed.
const INSTALLED_DEFAULT_PATH: &str = "/usr/share/hyprnux/appearance.json";

/// Legacy-tier `appearance.*` keys that map onto a **same-named** new-tier
/// top-level key — only their location moves (out from under `appearance`,
/// flattened alongside the former `designSystem.*` keys). See
/// `docs/appearance-schema.md`'s name-mapping table.
const LEGACY_APPEARANCE_KEYS: [&str; 3] = ["accentColor", "fontFamily", "fontFamilyMono"];

/// The default tier's value: [`EMBEDDED_DEFAULT_APPEARANCE`] with
/// `/usr/share/hyprnux/appearance.json` deep-merged on top when it exists
/// and parses as a JSON object — see [`default_tier`].
pub fn default_value() -> Value {
    default_tier(read_new_layer(Path::new(INSTALLED_DEFAULT_PATH)).as_ref())
}

/// The embedded defaults alone ([`EMBEDDED_DEFAULT_APPEARANCE`]), without the installed
/// defaults file: what a fresh install shows wherever it is read (hyprnux-glass writes the live
/// installer's glass from it).
pub fn embedded_default_value() -> Value {
    default_tier(None)
}

/// The default tier built from `installed` (the installed defaults file's
/// object, if any): the embedded defaults, with `installed` deep-merged on
/// top like any other tier. A key the installed file lacks — one added
/// after the package that installs it was built — keeps its embedded
/// default instead of having none. Never fails — a missing/malformed
/// embedded default (can't happen; it's compiled in and covered by
/// `appearance::tests`) falls back to
/// `serde_json::to_value(Appearance::default())` rather than panicking.
fn default_tier(installed: Option<&Value>) -> Value {
    let mut tier = serde_json::from_str(EMBEDDED_DEFAULT_APPEARANCE)
        .unwrap_or_else(|_| serde_json::to_value(Appearance::default()).unwrap_or(Value::Null));
    if let Some(installed) = installed {
        deep_merge(&mut tier, installed);
    }
    tier
}

/// The tier files [`load`] reads, from the lowest tier to the highest
/// (legacy system, system, legacy user, user); the two user tiers only
/// when the home folder is known ([`config_home`]). The embedded defaults
/// are the fifth tier, and never change. Every list of the appearance's
/// input files starts from this one ([`super::scheme::appearance_inputs`]),
/// so a tier added here reaches every watcher.
pub fn tier_paths() -> Vec<PathBuf> {
    [legacy_system_path(), system_path()]
        .into_iter()
        .chain(legacy_user_path())
        .chain(user_path())
        .collect()
}

/// `/etc/hyprnux/appearance.json` — the new-format system-wide override
/// tier.
pub fn system_path() -> PathBuf {
    PathBuf::from("/etc/hyprnux/appearance.json")
}

/// `$XDG_CONFIG_HOME/hyprnux/appearance.json` ([`config_home`]) — the
/// new-format per-user tier; `None` with no home folder known.
/// The only path [`set_user_value`]/[`remove_user_value`] ever write to —
/// see this module's "Writers" doc for who calls them.
pub fn user_path() -> Option<PathBuf> {
    Some(config_home()?.join("hyprnux").join("appearance.json"))
}

/// `/etc/hyprnux-shell/config.json` — the legacy system-wide tier, read
/// (never written) for its `designSystem`/`appearance` objects.
pub fn legacy_system_path() -> PathBuf {
    PathBuf::from("/etc/hyprnux-shell/config.json")
}

/// `$XDG_CONFIG_HOME/hyprnux-shell/config.json` ([`config_home`]) — the
/// legacy per-user tier, read for its `designSystem` object, the three
/// `appearance` keys and the `hyprglass.sync` switches `map_legacy_layer`
/// maps. Nothing writes those keys;
/// the shell and Settings still write their own sections of the file.
/// `None` with no home folder known.
pub fn legacy_user_path() -> Option<PathBuf> {
    Some(config_home()?.join("hyprnux-shell").join("config.json"))
}

/// `$XDG_CONFIG_HOME` per the XDG spec ([`crate::xdg::config_home`]: an
/// empty or relative value is ignored, `~/.config` applies), the folder
/// the user tiers sit under; `None` when the home folder is unknown too,
/// never a shared stand-in.
pub fn config_home() -> Option<PathBuf> {
    crate::xdg::config_home()
}

/// The error a user-tier writer returns with no home folder known: the
/// file has no place, and nothing is written.
pub(crate) fn no_home() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "no home folder: the user's appearance files have no place",
    )
}

/// The fully-resolved five-tier merge (see this module's doc), as raw JSON
/// — what `hyprnux-settings`' future appearance store reads/edits, and what
/// [`load`] deserializes into an [`Appearance`]. Exposed separately from
/// `load()` so a consumer that wants the raw merged tree (an editor showing
/// "what wins and from where", a debug dump) doesn't have to re-derive it
/// from a deserialized `Appearance` (which has already thrown away
/// `otherApps` and any key this version doesn't model).
pub fn effective_value() -> Value {
    let default = default_value();
    let legacy_etc = read_legacy_layer(&legacy_system_path());
    let new_etc = read_new_layer(&system_path());
    let legacy_user = legacy_user_path().and_then(|path| read_legacy_layer(&path));
    let new_user = user_path().and_then(|path| read_new_layer(&path));

    merge_tiers(
        new_user.as_ref(),
        legacy_user.as_ref(),
        new_etc.as_ref(),
        legacy_etc.as_ref(),
        &default,
    )
}

/// The system-only resolution: what Settings shows for an elevated
/// control, and what [`system_reset`]/a future "reset to system default"
/// affordance reverts a leaf *to*. Same three tiers [`effective_value`]
/// merges beneath its two user tiers — default → legacy system → new
/// system — with the same one-tier-down tombstone rule: a literal JSON
/// `null` anywhere in the new-system tier ([`system_path`]) skips exactly
/// the legacy-system tier ([`legacy_system_path`]) for that leaf/subtree,
/// falling through to the default tier, rather than the tombstoned leaf
/// merely becoming `null`. Built on [`merge_with_tombstone_tier`] — the
/// same helper [`effective_value`] uses for its own (new-user,
/// legacy-user) pair — so the two resolutions' tombstone semantics can't
/// drift apart.
///
/// The two user tiers ([`user_path`]/[`legacy_user_path`]) are not read at
/// all here: an elevated control's "what does the system say" view must
/// not be masked by whatever the current account's own preferences
/// override, which is exactly what [`effective_value`] would otherwise
/// show.
pub fn system_effective_value() -> Value {
    merge_system_tiers(
        read_new_layer(&system_path()).as_ref(),
        read_raw_layer(&legacy_system_path()).as_ref(),
        &default_value(),
    )
}

/// The pure half of [`system_effective_value`] — no file I/O, so a caller
/// that redirects the system files (`hyprnux-settings`' debug QA mode,
/// tests) can prove the exact cascade rules without reimplementing them.
/// `new_etc` is already flat, exactly like [`read_new_layer`]'s output — a
/// non-object value is treated like `None` (see that function's doc).
/// `legacy_etc` is the **raw** legacy `hyprnux-shell/config.json` root (not
/// yet key-mapped) — this function key-maps it itself via
/// [`map_legacy_layer`], the same as [`read_legacy_layer`] does for a real
/// file; a non-object value is treated like `None` here too. Semantics are
/// otherwise exactly [`system_effective_value`]'s own: `new_etc`'s
/// tombstones skip exactly the mapped `legacy_etc`, falling through to
/// `default` (see [`merge_with_tombstone_tier`]).
pub fn merge_system_tiers(
    new_etc: Option<&Value>,
    legacy_etc: Option<&Value>,
    default: &Value,
) -> Value {
    let new_etc = new_etc.filter(|v| v.is_object());
    let legacy_etc = legacy_etc.filter(|v| v.is_object()).map(map_legacy_layer);
    merge_with_tombstone_tier(new_etc, legacy_etc.as_ref(), &[], default)
}

/// Loads and deep-merges the five tiers into a single [`Appearance`]. Never
/// panics, never returns an error — every failure mode (missing file,
/// missing key, malformed JSON, a field that fails to deserialize)
/// degrades to the embedded default for the pieces that failed, without
/// discarding any other, still-valid field from the same merge.
///
/// Always returns `Appearance<()>` (i.e. `palette: None`) — this crate has
/// no concept of `hyprnux-ui`'s `iced::Color`-typed Material You palette
/// (derived state read from a separate binary's output file, not part of
/// the five-tier cascade at all). `hyprnux-ui`'s own
/// `appearance::cascade::load` wraps this function and fills that slot in
/// via [`Appearance::with_palette`] — see that method's doc.
pub fn load() -> Appearance {
    deserialize_tolerant(effective_value()).clamped()
}

/// `glass.usage` of the merged cascade ([`effective_value`]), read tolerantly by
/// [`GlassUsage::from_glass_json`]: where the compositor draws Hyprnux's glass. Read only here,
/// on demand, never by [`load`], so nothing that loads the appearance pays for it.
pub fn load_glass_usage() -> GlassUsage {
    GlassUsage::from_glass_json(effective_value().get("glass").unwrap_or(&Value::Null))
}

/// Merges the five tiers (see this module's doc for the precedence order
/// and the tombstone rule) into one JSON tree. `legacy_user`/`legacy_etc`
/// must already be key-mapped (see [`map_legacy_layer`]) — this function
/// itself only ever does plain leaf-level merging and the new-user
/// tombstone pass, nothing name-aware.
fn merge_tiers(
    new_user: Option<&Value>,
    legacy_user: Option<&Value>,
    new_etc: Option<&Value>,
    legacy_etc: Option<&Value>,
    default: &Value,
) -> Value {
    // `new_user` tombstones skip exactly `legacy_user`, falling through to
    // `new_etc → legacy_etc → default` (plain deep merge, no further
    // tombstone treatment) — see [`merge_with_tombstone_tier`].
    merge_with_tombstone_tier(new_user, legacy_user, &[new_etc, legacy_etc], default)
}

/// Deep-merges an ordered tier stack with a single tombstone rule applied
/// at its top: `top` wins outright for any leaf/subtree it sets to a
/// non-`null` value, and a literal JSON `null` anywhere in it skips exactly
/// `skip` — the tier directly beneath it — falling through to whatever
/// `rest` (every remaining tier, highest precedence first) resolves to
/// once merged onto `default`. A leaf/subtree `top` doesn't mention at all
/// falls through normally, to `skip ⊕ rest ⊕ default` (i.e. `skip`'s
/// contribution is *not* skipped there — only an explicit tombstone skips
/// it).
///
/// This is the one place the tombstone rule (see this module's doc) is
/// implemented — [`effective_value`] calls it with `top = new_user`,
/// `skip = legacy_user`, `rest = [new_etc, legacy_etc]`;
/// [`system_effective_value`] calls it with `top = new_etc`,
/// `skip = legacy_etc`, `rest = []` — so the two resolutions' tombstone
/// semantics are guaranteed to match rather than being maintained as two
/// separate copies of the same logic.
fn merge_with_tombstone_tier(
    top: Option<&Value>,
    skip: Option<&Value>,
    rest: &[Option<&Value>],
    default: &Value,
) -> Value {
    // `rest`, lowest precedence first, merged onto `default` — what `top`
    // falls through to when it tombstones a leaf, skipping `skip`.
    let mut beneath = default.clone();
    for layer in rest.iter().copied().rev().flatten() {
        deep_merge(&mut beneath, layer);
    }

    // `skip` merged on top of that — what `top` falls through to for any
    // leaf/subtree it doesn't mention at all (no tombstone involved).
    let mut base = beneath.clone();
    if let Some(layer) = skip {
        deep_merge(&mut base, layer);
    }

    match top {
        Some(layer) => merge_tombstone(&base, layer, &beneath),
        None => base,
    }
}

/// Deserializes a merged `appearance.json` object into an [`Appearance`],
/// degrading one field at a time rather than all-or-nothing.
///
/// The whole struct usually deserializes in a single shot (the fast path
/// below). But none of `Appearance`'s enum fields (`ThemeMode`,
/// `ChromeStyle`, `NavStyle`, …) has a `#[serde(other)]` catch-all, so an
/// unrecognized value in *any one* field — a stale variant name left over
/// from a rename, a hand-edit typo — makes `serde_json::from_value` fail
/// for the **entire** struct. Naively falling back to
/// `Appearance::default()` at that point would silently discard every
/// other field in `merged`, including deliberately customized ones with
/// nothing wrong with them (`roundness`, `accentColor`, …), just because
/// one unrelated field was bad.
///
/// Instead, each known top-level key is re-parsed on its own via
/// [`tolerant_value`], falling back to `Appearance::default()`'s own value
/// for exactly the keys that fail — an unknown key (a future field this
/// version doesn't model, `otherApps`) is simply never looked at, matching
/// how an ordinary whole-struct deserialize already ignores it. `fontSizes`
/// gets one further level of the same treatment — see
/// [`tolerant_font_sizes`] — so a single bad sub-field (`caption: "big"`)
/// doesn't default the other three.
///
/// `pub` so `hyprnux-ui`'s own `desktop_sync_vectors_match_typography_derive`
/// test (in that crate's `appearance.rs`, since it also needs
/// `crate::tokens::Typography::derive`) can reach it directly.
///
/// [`Appearance::glass_looks`] and [`Appearance::glass_dialog`] are read here from the same
/// `glass` key, whichever path the rest took.
pub fn deserialize_tolerant(merged: Value) -> Appearance {
    let glass = merged.get("glass").unwrap_or(&Value::Null);
    let glass_looks = LooksConfig::from_json(glass);
    let glass_dialog = crate::glass::dialog_override(glass);
    if let Ok(appearance) = serde_json::from_value::<Appearance>(merged.clone()) {
        return Appearance {
            glass_looks,
            glass_dialog,
            ..appearance
        };
    }

    let fallback = Appearance::default();
    let Some(map) = merged.as_object() else {
        return fallback;
    };

    Appearance {
        theme: tolerant_value(map.get("theme"), "theme", fallback.theme),
        theme_schedule: match map.get("themeSchedule") {
            Some(value) => tolerant_theme_schedule(value, fallback.theme_schedule),
            None => fallback.theme_schedule,
        },
        background: tolerant_value(map.get("background"), "background", fallback.background),
        increase_contrast: tolerant_value(
            map.get("increaseContrast"),
            "increaseContrast",
            fallback.increase_contrast,
        ),
        reduce_transparency: tolerant_value(
            map.get("reduceTransparency"),
            "reduceTransparency",
            fallback.reduce_transparency,
        ),
        reduce_motion: tolerant_value(
            map.get("reduceMotion"),
            "reduceMotion",
            fallback.reduce_motion,
        ),
        roundness: tolerant_value(map.get("roundness"), "roundness", fallback.roundness),
        window_controls: tolerant_value(
            map.get("windowControls"),
            "windowControls",
            fallback.window_controls,
        ),
        show_window_title: tolerant_value(
            map.get("showWindowTitle"),
            "showWindowTitle",
            fallback.show_window_title,
        ),
        show_app_menus: tolerant_value(
            map.get("showAppMenus"),
            "showAppMenus",
            fallback.show_app_menus,
        ),
        window_controls_style: tolerant_value(
            map.get("windowControlsStyle"),
            "windowControlsStyle",
            fallback.window_controls_style,
        ),
        window_controls_side: tolerant_value(
            map.get("windowControlsSide"),
            "windowControlsSide",
            fallback.window_controls_side,
        ),
        super_key_style: tolerant_value(
            map.get("superKeyStyle"),
            "superKeyStyle",
            fallback.super_key_style,
        ),
        secondary_button_style: tolerant_value(
            map.get("secondaryButtonStyle"),
            "secondaryButtonStyle",
            fallback.secondary_button_style,
        ),
        navigation_style: tolerant_value(
            map.get("navigationStyle"),
            "navigationStyle",
            fallback.navigation_style,
        ),
        shell_composition: tolerant_value(
            map.get("shellComposition"),
            "shellComposition",
            fallback.shell_composition,
        ),
        text_legibility: tolerant_value(
            map.get("textLegibility"),
            "textLegibility",
            fallback.text_legibility,
        ),
        accent_color: tolerant_value(map.get("accentColor"), "accentColor", fallback.accent_color),
        color_scheme: match map.get("colorScheme") {
            Some(value) => tolerant_color_scheme(value, fallback.color_scheme),
            None => fallback.color_scheme,
        },
        // Derived state, not part of the merged JSON tree at all (see
        // `Appearance::palette`'s doc) — this crate has no palette type of
        // its own; `hyprnux-ui`'s `cascade::load` wrapper fills this slot in
        // via `Appearance::with_palette` after calling this crate's `load`.
        palette: None,
        fonts: super::FontPrefs {
            family: tolerant_value(map.get("fontFamily"), "fontFamily", fallback.fonts.family),
            mono: tolerant_value(
                map.get("fontFamilyMono"),
                "fontFamilyMono",
                fallback.fonts.mono,
            ),
            small: tolerant_value(
                map.get("fontFamilySmall"),
                "fontFamilySmall",
                fallback.fonts.small,
            ),
            menu: tolerant_value(
                map.get("fontFamilyMenu"),
                "fontFamilyMenu",
                fallback.fonts.menu,
            ),
            window_title: tolerant_value(
                map.get("fontFamilyWindowTitle"),
                "fontFamilyWindowTitle",
                fallback.fonts.window_title,
            ),
            scale: tolerant_value(map.get("textScale"), "textScale", fallback.fonts.scale),
            sizes: match map.get("fontSizes") {
                Some(value) => tolerant_font_sizes(value, fallback.fonts.sizes),
                None => fallback.fonts.sizes,
            },
        },
        glass_looks,
        glass_dialog,
    }
}

/// Parses `value` as `T`, falling back to `fallback` (with a one-line
/// stderr warning naming `label`) on any deserialize error. `value` being
/// entirely absent from the merged object is not a warning-worthy failure
/// — it's silently `fallback`, same as an ordinary missing key with
/// `#[serde(default)]` would produce.
fn tolerant_value<T: serde::de::DeserializeOwned>(
    value: Option<&Value>,
    label: &str,
    fallback: T,
) -> T {
    match value {
        None => fallback,
        Some(value) => serde_json::from_value(value.clone()).unwrap_or_else(|err| {
            eprintln!(
                "hyprnux-appearance: appearance.{label} failed to parse ({err}); keeping the default for that field only"
            );
            fallback
        }),
    }
}

/// One level down from [`tolerant_value`]'s usual granularity: `fontSizes`
/// is itself an object, so a single bad sub-field (e.g. a stray string in
/// `caption`) is isolated the same way the top level isolates a single bad
/// top-level key, rather than defaulting the whole `fontSizes` group.
fn tolerant_font_sizes(value: &Value, fallback: FontSizes) -> FontSizes {
    if let Ok(sizes) = serde_json::from_value::<FontSizes>(value.clone()) {
        return sizes;
    }
    let Some(map) = value.as_object() else {
        eprintln!(
            "hyprnux-appearance: appearance.fontSizes failed to parse (not an object); keeping the default for the whole group"
        );
        return fallback;
    };
    FontSizes {
        body: tolerant_value(map.get("body"), "fontSizes.body", fallback.body),
        caption: tolerant_value(map.get("caption"), "fontSizes.caption", fallback.caption),
        heading: tolerant_value(map.get("heading"), "fontSizes.heading", fallback.heading),
        mono: tolerant_value(map.get("mono"), "fontSizes.mono", fallback.mono),
        menu: tolerant_value(map.get("menu"), "fontSizes.menu", fallback.menu),
        window_title: tolerant_value(
            map.get("windowTitle"),
            "fontSizes.windowTitle",
            fallback.window_title,
        ),
    }
}

/// One level down from [`tolerant_value`]'s usual granularity, same
/// convention as [`tolerant_font_sizes`]: `themeSchedule` is itself an
/// object, so a single bad sub-field (e.g. an out-of-shape `location`, or a
/// non-numeric `lat`/`lon`) doesn't discard `mode`/`customStart`/`customEnd`
/// (or each other) alongside it.
pub(crate) fn tolerant_theme_schedule(value: &Value, fallback: ThemeSchedule) -> ThemeSchedule {
    if let Ok(schedule) = serde_json::from_value::<ThemeSchedule>(value.clone()) {
        return schedule;
    }
    let Some(map) = value.as_object() else {
        eprintln!(
            "hyprnux-appearance: appearance.themeSchedule failed to parse (not an object); keeping the default for the whole group"
        );
        return fallback;
    };
    ThemeSchedule {
        mode: tolerant_value(map.get("mode"), "themeSchedule.mode", fallback.mode),
        location: tolerant_value(
            map.get("location"),
            "themeSchedule.location",
            fallback.location,
        ),
        lat: tolerant_value(map.get("lat"), "themeSchedule.lat", fallback.lat),
        lon: tolerant_value(map.get("lon"), "themeSchedule.lon", fallback.lon),
        custom_start: tolerant_value(
            map.get("customStart"),
            "themeSchedule.customStart",
            fallback.custom_start,
        ),
        custom_end: tolerant_value(
            map.get("customEnd"),
            "themeSchedule.customEnd",
            fallback.custom_end,
        ),
    }
}

/// One level down from [`tolerant_value`]'s usual granularity, same
/// convention as [`tolerant_theme_schedule`]: `colorScheme` is itself an
/// object, so an unrecognized `source` doesn't also discard an otherwise
/// valid `variant` (or vice versa).
pub(crate) fn tolerant_color_scheme(
    value: &Value,
    fallback: super::ColorSchemeConfig,
) -> super::ColorSchemeConfig {
    if let Ok(scheme) = serde_json::from_value::<super::ColorSchemeConfig>(value.clone()) {
        return scheme;
    }
    let Some(map) = value.as_object() else {
        eprintln!(
            "hyprnux-appearance: appearance.colorScheme failed to parse (not an object); keeping the default for the whole group"
        );
        return fallback;
    };
    super::ColorSchemeConfig {
        source: tolerant_value(map.get("source"), "colorScheme.source", fallback.source),
        variant: tolerant_value(map.get("variant"), "colorScheme.variant", fallback.variant),
    }
}

/// Reads `path` as JSON, returning it only if it parses and is itself an
/// object — `None` for a missing file, an unreadable file, malformed JSON,
/// or a well-formed non-object value ("this tier has no override", exactly
/// like a missing file). The shared raw-read primitive [`read_new_layer`]
/// (already flat) and [`read_raw_layer`] (still to be key-mapped) are both
/// built from, so the two can't drift on what counts as absent.
#[cfg(unix)]
fn read_json_object_layer(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value.is_object().then_some(value)
}

/// Where there is no XDG nothing of the system is read: no tier has an override, only the embedded defaults apply.
#[cfg(not(unix))]
fn read_json_object_layer(_path: &Path) -> Option<Value> {
    None
}

/// Reads a new-format layer (`user_path()`/`system_path()`, already flat,
/// no key mapping needed) — see [`read_json_object_layer`].
fn read_new_layer(path: &Path) -> Option<Value> {
    read_json_object_layer(path)
}

/// Reads a legacy shell-config root object (`legacy_user_path()`/
/// `legacy_system_path()`) **without** mapping it — the raw-read half of
/// [`read_legacy_layer`], split out so a real file read and
/// [`merge_system_tiers`]'s pure path (which is handed this same raw shape
/// by its caller) apply [`map_legacy_layer`] identically and can't drift.
/// `None` under the same conditions as [`read_json_object_layer`].
fn read_raw_layer(path: &Path) -> Option<Value> {
    read_json_object_layer(path)
}

/// Reads a legacy shell-config layer (`legacy_user_path()`/
/// `legacy_system_path()`) and key-maps it onto the new flat shape — see
/// [`map_legacy_layer`]. `None` under the same conditions as
/// [`read_new_layer`].
fn read_legacy_layer(path: &Path) -> Option<Value> {
    read_raw_layer(path).map(|root| map_legacy_layer(&root))
}

/// Flattens a legacy shell-config root object into the new tier shape: its
/// `designSystem` object (prefix dropped, no renames — every key stays
/// exactly as it was named there) overlaid with the three `appearance.*`
/// keys this schema also carries, under the same names (only their
/// location moves — see `docs/appearance-schema.md`'s name-mapping table),
/// and with each boolean `hyprglass.sync.<use>` as `glass.usage.<use>`
/// (one of [`GlassUsage::KEYS`]; any other value is left out).
/// Anything else in `root` (`bar`, `shell`, …) is irrelevant to this tier
/// and left untouched.
fn map_legacy_layer(root: &Value) -> Value {
    let mut layer = root
        .get("designSystem")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));

    if let Some(appearance) = root.get("appearance").and_then(Value::as_object) {
        let map = layer.as_object_mut().expect("ensured object above");
        for key in LEGACY_APPEARANCE_KEYS {
            if let Some(value) = appearance.get(key) {
                map.insert(key.to_string(), value.clone());
            }
        }
    }

    let sync = root
        .get("hyprglass")
        .and_then(|hyprglass| hyprglass.get("sync"));
    if let Some(sync) = sync.and_then(Value::as_object) {
        let usage: Map<String, Value> = GlassUsage::KEYS
            .iter()
            .filter_map(|&key| {
                sync.get(key)
                    .filter(|value| value.is_boolean())
                    .map(|value| (key.to_string(), value.clone()))
            })
            .collect();
        if !usage.is_empty() {
            deep_merge(
                &mut layer,
                &serde_json::json!({ "glass": { "usage": Value::Object(usage) } }),
            );
        }
    }
    layer
}

/// Recursively merges `patch` onto `base`. Objects merge key-by-key
/// (recursively); anything else (scalars, arrays, or a type mismatch
/// between the two) is a full overwrite from `patch`. This is what lets a
/// system/user override set just `theme` without needing to repeat every
/// other field, and what makes an array a leaf (never index-merged).
fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(base_map), Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                deep_merge(base_map.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base_slot, patch_value) => {
            *base_slot = patch_value.clone();
        }
    }
}

/// Merges `overlay` onto `base`, treating an explicit JSON `null` anywhere
/// in `overlay` as a tombstone: instead of the leaf/subtree becoming
/// `null`, it reverts to `beneath`'s value at that same path. Used for
/// exactly one pairing (see [`merge_tiers`]): `overlay` is the new-user
/// tier, `base` is the system tiers merged with the legacy-user tier on
/// top, `beneath` is the system tiers *without* the legacy-user tier — so
/// a tombstoned leaf skips legacy-user specifically, not the system tiers
/// beneath it. A tombstoned key `beneath` doesn't have at all (a
/// `glass.apps.<id>` entry only the user ever set) is removed, never left
/// as `null`: there is nothing for it to revert to.
fn merge_tombstone(base: &Value, overlay: &Value, beneath: &Value) -> Value {
    match overlay {
        Value::Null => beneath.clone(),
        Value::Object(overlay_map) => {
            let mut result = base.as_object().cloned().unwrap_or_default();
            for (key, value) in overlay_map {
                if value.is_null() && beneath.get(key).is_none() {
                    result.remove(key);
                    continue;
                }
                let base_child = base.get(key).cloned().unwrap_or(Value::Null);
                let beneath_child = beneath.get(key).cloned().unwrap_or(Value::Null);
                result.insert(
                    key.clone(),
                    merge_tombstone(&base_child, value, &beneath_child),
                );
            }
            Value::Object(result)
        }
        other => other.clone(),
    }
}

/// Reads `path` as a JSON object, or an empty one if it's missing,
/// unreadable, malformed, or not itself an object — the common
/// read-before-modify half of every writer in this module (and, via
/// [`super::state_path`], the separate contrast-score state file).
#[cfg(unix)]
pub(crate) fn read_json_object(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// [`read_json_object`] where nothing of the system is read: an empty object.
#[cfg(not(unix))]
pub(crate) fn read_json_object(_path: &Path) -> Value {
    Value::Object(Map::new())
}

/// Writes `root` to `path`, pretty-printed, through
/// [`crate::fs::write_atomic`]: a reader (or this crate's own inotify
/// watcher) never observes a partially-written file, a symlinked file
/// (dotfiles) is written through, and an existing file keeps its
/// permissions.
pub(crate) fn write_json_atomically(path: &Path, root: &Value) -> std::io::Result<()> {
    let content = serde_json::to_string_pretty(root)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    crate::fs::write_atomic(path, content.as_bytes())
}

/// Sets `root.<dotted key>`, creating intermediate objects as needed. If
/// `root` (or any intermediate segment along `key`'s path) isn't already an
/// object, it's replaced outright by a fresh one — there's no "other key"
/// to preserve on a bare scalar/array/`null`, so this never merges into or
/// errors over one. [`with_value`] is the pure, `Value`-in-`Value`-out
/// wrapper around this that every writer in this module shares.
fn set_dotted(root: &mut Value, key: &str, value: Value) {
    let mut parts = key.split('.').peekable();
    let mut cursor = root;
    while let Some(part) = parts.next() {
        if !cursor.is_object() {
            *cursor = Value::Object(Map::new());
        }
        let map = cursor.as_object_mut().expect("just ensured object above");
        if parts.peek().is_none() {
            map.insert(part.to_string(), value);
            return;
        }
        cursor = map
            .entry(part.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
    }
}

/// Pure read-modify-write of one dotted leaf (e.g. `"fontSizes.body"`) onto
/// `doc`: returns a new `Value` with `key` set to `value`, creating
/// intermediate objects as needed and leaving every other key already in
/// `doc` — at every level — untouched. `value: Value::Null` stores a
/// literal JSON `null`; it's this function's caller that decides whether
/// that `null` means anything special ([`remove_user_value`]/
/// [`system_reset`] use it for the tombstone convention this module's doc
/// describes — see [`merge_tombstone`]/[`merge_with_tombstone_tier`] for
/// where that convention is actually interpreted; `with_value` itself has
/// no opinion on it).
///
/// If `doc` (or any intermediate segment along `key`'s dotted path) isn't
/// an object — a stray scalar, an array, `Value::Null` itself — it's
/// replaced outright by a fresh object holding just `key`: there's no
/// "other key" to preserve on something that was never an object, so this
/// discards it rather than erroring or attempting to merge into it (see
/// [`set_dotted`], which this delegates to).
///
/// This is the pure, shared half of every writer in this module:
/// [`set_user_value`] (below) and `hyprnux-settings`' own elevated
/// new-system-tier writer both build on this one function for their
/// in-memory read-modify-write — only the surrounding I/O (which file, the
/// atomic write, and — for `/etc` — the pkexec elevation) differs between
/// them.
pub fn with_value(doc: Value, key: &str, value: Value) -> Value {
    let mut root = doc;
    set_dotted(&mut root, key, value);
    root
}

/// Updates only `<key>` (dotted, e.g. `"fontSizes.body"`) in the new-format
/// user preferences file ([`user_path`]), creating the file — and any
/// missing parent directories — if it doesn't exist yet, and preserving
/// every other top-level key already in it, known or not (`otherApps`, a
/// future field this version doesn't model).
///
/// With no home folder known, refuses with `NotFound` and writes nothing.
///
/// See this module's "Writers" doc: nothing inside this crate or
/// `hyprnux-ui` calls this.
pub fn set_user_value(key: &str, value: Value) -> std::io::Result<()> {
    let path = user_path().ok_or_else(no_home)?;
    let root = with_value(read_json_object(&path), key, value);
    write_json_atomically(&path, &root)
}

/// Tombstones `key` in the new-format user preferences file — writes a
/// literal JSON `null`, which [`effective_value`]'s merge treats specially
/// (see this module's tombstone doc): resolution for that key/subtree
/// skips the legacy-user tier and continues at the system tiers/default,
/// rather than the key simply being absent (which would instead let the
/// legacy-user tier's own value for it show back through).
pub fn remove_user_value(key: &str) -> std::io::Result<()> {
    set_user_value(key, Value::Null)
}

/// Resets `key` in the **new-system** tier ([`system_path`]) back to
/// "whatever the shipped/admin value says": `with_value(doc, key,
/// Value::Null)` — a tombstone (see this module's tombstone doc and
/// [`system_effective_value`]'s doc) so a [`legacy_system_path`] value
/// underneath it can't reappear, same reasoning as [`remove_user_value`]
/// one tier down. Pure, like [`with_value`]: `doc` is the new-system
/// tier's current JSON, as `hyprnux-settings`' elevated writer read it, and
/// the returned `Value` is what that writer hands to its own pkexec'd
/// atomic-write path — this function never touches disk itself (see this
/// module's "System-tier edits" doc: this crate never elevates, never
/// writes `/etc`).
pub fn system_reset(doc: Value, key: &str) -> Value {
    with_value(doc, key, Value::Null)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::appearance::{BackgroundMode, FontPrefs, LiquidPresetName, ThemeMode};
    use crate::testing::ScratchDir;

    /// Runs `f` with `vars` set, under the crate's
    /// [`crate::testing::env_lock`].
    fn with_env<T>(vars: &[(&str, &str)], f: impl FnOnce() -> T) -> T {
        let _env = crate::testing::env_lock();
        for (k, v) in vars {
            unsafe { std::env::set_var(k, v) };
        }
        let result = f();
        for (k, _) in vars {
            unsafe { std::env::remove_var(k) };
        }
        result
    }

    /// [`load`] over the user tiers alone, on the embedded defaults
    /// ([`default_tier`]`(None)`): never the installed
    /// `/usr/share/hyprnux/appearance.json` nor the `/etc` tiers, so a test
    /// of the user tiers' fallbacks doesn't depend on what this machine has
    /// installed (an older package's defaults file differs from the
    /// embedded one until it is rebuilt).
    fn load_user_tiers_only() -> Appearance {
        let legacy_user = legacy_user_path().and_then(|path| read_legacy_layer(&path));
        let new_user = user_path().and_then(|path| read_new_layer(&path));
        let merged = merge_tiers(
            new_user.as_ref(),
            legacy_user.as_ref(),
            None,
            None,
            &default_tier(None),
        );
        deserialize_tolerant(merged).clamped()
    }

    /// A test's own folder ([`ScratchDir`]): `XDG_CONFIG_HOME`/
    /// `XDG_STATE_HOME` point tests at a subdirectory of it, so nothing
    /// here ever touches the user's real config.
    fn temp_dir(label: &str) -> ScratchDir {
        ScratchDir::new(&format!("cascade-{label}"))
    }

    /// An empty or relative `XDG_CONFIG_HOME` is ignored (the XDG spec):
    /// the user tiers fall back under `$HOME`, never under the working
    /// directory. (`XDG_STATE_HOME` takes the same rule, `crate::xdg`'s
    /// tests; it is left alone here, `appearance`'s own tests set it under
    /// another lock.)
    #[test]
    fn an_empty_or_relative_xdg_value_falls_back_under_home() {
        let home = "/nonexistent-hyprnux-test-home-xyz";
        for value in ["", "rel/dir"] {
            with_env(&[("XDG_CONFIG_HOME", value), ("HOME", home)], || {
                let config = PathBuf::from(home).join(".config");
                assert_eq!(user_path(), Some(config.join("hyprnux/appearance.json")));
                assert_eq!(
                    legacy_user_path(),
                    Some(config.join("hyprnux-shell/config.json"))
                );
            });
        }
        with_env(&[("XDG_CONFIG_HOME", "/srv/cfg"), ("HOME", home)], || {
            assert_eq!(
                user_path(),
                Some(PathBuf::from("/srv/cfg/hyprnux/appearance.json"))
            );
        });
    }

    #[test]
    fn load_with_no_files_matches_default() {
        with_env(
            &[
                ("XDG_CONFIG_HOME", "/nonexistent-hyprnux-test-dir-xyz"),
                ("HOME", "/nonexistent-hyprnux-test-dir-xyz"),
            ],
            || {
                assert_eq!(load_user_tiers_only(), Appearance::default());
            },
        );
    }

    #[test]
    fn deep_merge_overrides_only_touched_keys() {
        let mut base = serde_json::json!({
            "theme": "system",
            "roundness": 1.0,
            "background": {"mode": "liquidPreset", "preset": "frosted"},
        });
        let patch = serde_json::json!({"theme": "dark"});
        deep_merge(&mut base, &patch);
        assert_eq!(base["theme"], "dark");
        assert_eq!(base["roundness"], 1.0);
        assert_eq!(base["background"]["preset"], "frosted");
    }

    fn embedded_default() -> Value {
        serde_json::from_str(EMBEDDED_DEFAULT_APPEARANCE).expect("embedded default parses")
    }

    /// An installed defaults file without a key added since it was built
    /// leaves that key its embedded default, while its own keys win.
    #[test]
    fn a_partial_installed_default_keeps_the_embedded_keys_it_lacks() {
        let installed = serde_json::json!({"accentColor": "#E5484D", "theme": "dark"});
        let tier = default_tier(Some(&installed));
        assert_eq!(tier["accentColor"], "#E5484D");
        assert_eq!(tier["theme"], "dark");
        assert_eq!(
            tier["secondaryButtonStyle"],
            embedded_default()["secondaryButtonStyle"]
        );
        let mut expected = embedded_default();
        deep_merge(&mut expected, &installed);
        assert_eq!(tier, expected);
    }

    /// The merge is deep: an installed file setting one leaf of an object
    /// keeps the object's other embedded leaves.
    #[test]
    fn an_installed_default_merges_nested_keys_leaf_by_leaf() {
        let installed =
            serde_json::json!({"fontSizes": {"body": 15}, "glass": {"preset": "clear"}});
        let tier = default_tier(Some(&installed));
        let embedded = embedded_default();
        assert_eq!(tier["fontSizes"]["body"], 15);
        assert_eq!(
            tier["fontSizes"]["caption"],
            embedded["fontSizes"]["caption"]
        );
        assert_eq!(tier["glass"]["preset"], "clear");
        assert_eq!(tier["glass"]["apps"], embedded["glass"]["apps"]);
    }

    /// With no installed file, or one that isn't a JSON object, the tier
    /// is exactly the embedded default.
    #[test]
    fn a_missing_or_malformed_installed_default_is_ignored() {
        assert_eq!(default_tier(None), embedded_default());
        let scratch = temp_dir("default-tier");
        let dir = scratch.path();
        for (name, text) in [("broken.json", "{ not json"), ("array.json", "[1, 2]")] {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            assert_eq!(read_new_layer(&path), None, "{name}");
            assert_eq!(
                default_tier(read_new_layer(&path).as_ref()),
                embedded_default()
            );
        }
    }

    /// An installed file with every key the embedded one has resolves to
    /// that file alone, as before.
    #[test]
    fn a_complete_installed_default_resolves_to_itself() {
        let mut installed = embedded_default();
        installed["accentColor"] = serde_json::json!("#30A46C");
        installed["fontSizes"]["body"] = serde_json::json!(16);
        assert_eq!(default_tier(Some(&installed)), installed);
    }

    #[test]
    fn arrays_are_leaves_replaced_whole() {
        let mut base = serde_json::json!({"otherApps": {"list": [1, 2, 3]}});
        let patch = serde_json::json!({"otherApps": {"list": [9]}});
        deep_merge(&mut base, &patch);
        assert_eq!(base["otherApps"]["list"], serde_json::json!([9]));
    }

    /// `glass` follows the same generic leaf-merge/tombstone rule as every other key: a
    /// user-tier override sets just `glass.preset`, leaving `glass.apps` to fall through to the
    /// default tier untouched.
    #[test]
    fn glass_section_merges_and_tombstones_like_any_other_leaf() {
        let scratch = temp_dir("glass-merge");

        let dir = scratch.path();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            set_user_value("glass", serde_json::json!({"preset": "frosted"})).unwrap();

            let merged = effective_value();
            assert_eq!(merged["glass"]["preset"], "frosted");
            assert_eq!(merged["glass"]["apps"], serde_json::json!({}));
            let looks = load().glass_looks;
            assert_eq!(looks.default.as_deref(), Some("frosted"));
            assert!(looks.apps.is_empty());

            // Tombstone reverts to the embedded default's own `preset`.
            remove_user_value("glass").unwrap();
            assert_eq!(effective_value()["glass"]["preset"], "hyprnux");
            assert_eq!(load().glass_looks, LooksConfig::default());
        });
    }

    /// `glass_looks` reads the `glass` section as looks on both parse paths: a looks-shaped
    /// section as is, a preset-shaped one through the migration, and a file whose other keys
    /// fail to parse still keeps it.
    #[test]
    fn glass_looks_reads_the_glass_section_on_both_paths() {
        use crate::glass::{resolve_look_name, LooksConfig, Slot};

        let looks = deserialize_tolerant(serde_json::json!({
            "glass": {"slots": {"small": "frosted"}, "apps": {"foot": "clear"}}
        }))
        .glass_looks;
        assert_eq!(
            looks.slots.get(&Slot::Small).map(String::as_str),
            Some("frosted")
        );
        assert_eq!(looks.apps.get("foot").map(String::as_str), Some("clear"));

        let migrated = deserialize_tolerant(serde_json::json!({
            "theme": 42,
            "glass": {"preset": "frosted"}
        }))
        .glass_looks;
        assert_eq!(migrated.default.as_deref(), Some("frosted"));
        assert!(migrated.slots.is_empty());
        for slot in Slot::ALL {
            assert_eq!(resolve_look_name(&migrated, slot, None, None), "frosted");
        }

        assert_eq!(
            deserialize_tolerant(serde_json::json!({})).glass_looks,
            LooksConfig::default()
        );
    }

    /// `glass_dialog` reads `glass.dialog` on both parse paths, and is `None` without it.
    #[test]
    fn glass_dialog_reads_the_glass_section_on_both_paths() {
        let glass = serde_json::json!({ "dialog": { "blur_strength": 2.0 } });
        for merged in [
            serde_json::json!({ "glass": glass }),
            serde_json::json!({ "theme": 42, "glass": glass }),
        ] {
            let over = deserialize_tolerant(merged).glass_dialog.expect("read");
            assert_eq!(over.shared.blur_strength, Some(2.0));
        }
        assert_eq!(
            deserialize_tolerant(serde_json::json!({})).glass_dialog,
            None
        );
    }

    /// `glass.usage` is read through the cascade: a user key sets that use alone, its
    /// tombstone gives the default back, and the rest of the `glass` section is untouched.
    #[test]
    fn glass_usage_reads_through_the_cascade() {
        use crate::glass::GlassUsage;
        let scratch = temp_dir("glass-usage");
        let dir = scratch.path();
        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            assert_eq!(load_glass_usage(), GlassUsage::default());

            set_user_value("glass.usage.bar", serde_json::json!(false)).unwrap();
            assert_eq!(
                load_glass_usage(),
                GlassUsage {
                    bar: false,
                    ..GlassUsage::default()
                }
            );
            assert_eq!(effective_value()["glass"]["preset"], "hyprnux");
            assert_eq!(load().glass_looks, LooksConfig::default());

            remove_user_value("glass.usage.bar").unwrap();
            assert_eq!(load_glass_usage(), GlassUsage::default());
        });
    }

    /// A symlinked file is written through and stays a link, its
    /// permissions are kept, and no temp file is left behind.
    #[test]
    fn an_atomic_write_keeps_a_symlink_and_the_file_s_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = temp_dir("atomic");

        let dir = scratch.path();
        let dotfiles = dir.join("dotfiles");
        std::fs::create_dir_all(&dotfiles).unwrap();
        let real = dotfiles.join("appearance.json");
        std::fs::write(&real, "{}").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("appearance.json");
        std::os::unix::fs::symlink("dotfiles/appearance.json", &link).unwrap();

        write_json_atomically(&link, &serde_json::json!({"theme": "light"})).unwrap();

        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(read_json_object(&real)["theme"], "light");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let leftovers: Vec<_> = std::fs::read_dir(&dotfiles)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "appearance.json")
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
    }

    /// A write that can't land leaves no temp file and the old content in
    /// place.
    #[test]
    fn a_failed_atomic_write_leaves_the_file_and_no_temp() {
        let scratch = temp_dir("atomic-fail");
        let dir = scratch.path();
        // A directory where the file should be: the rename over it fails.
        let target = dir.join("appearance.json");
        std::fs::create_dir_all(target.join("occupied")).unwrap();

        assert!(write_json_atomically(&target, &serde_json::json!({})).is_err());
        let names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("appearance.json")]);
        assert!(target.join("occupied").is_dir());
    }

    #[test]
    fn write_then_load_round_trips_through_a_real_tmp_dir() {
        let scratch = temp_dir("roundtrip");
        let dir = scratch.path();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            set_user_value("theme", serde_json::Value::String("light".into())).unwrap();
            set_user_value(
                "background",
                serde_json::to_value(BackgroundMode::LiquidPreset {
                    preset: LiquidPresetName::Frosted,
                })
                .unwrap(),
            )
            .unwrap();

            let loaded = load();
            assert_eq!(loaded.theme, ThemeMode::Light);
            assert_eq!(
                loaded.background,
                BackgroundMode::LiquidPreset {
                    preset: LiquidPresetName::Frosted
                }
            );
        });
    }

    #[test]
    fn set_user_value_preserves_unrelated_top_level_keys() {
        let scratch = temp_dir("preserve");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{"otherApps": {"foo": true}, "roundness": 0.5}"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            set_user_value("theme", serde_json::Value::String("dark".into())).unwrap();
            let text = std::fs::read_to_string(user_path().unwrap()).unwrap();
            let root: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(root["otherApps"]["foo"], true);
            assert_eq!(root["roundness"], 0.5);
            assert_eq!(root["theme"], "dark");
        });
    }

    #[test]
    fn remove_user_value_writes_a_tombstone_null() {
        let scratch = temp_dir("tombstone-write");
        let dir = scratch.path();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            remove_user_value("accentColor").unwrap();
            let text = std::fs::read_to_string(user_path().unwrap()).unwrap();
            let root: Value = serde_json::from_str(&text).unwrap();
            assert!(root["accentColor"].is_null());
        });
    }

    #[test]
    fn malformed_json_falls_back_to_default() {
        let scratch = temp_dir("malformed");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            "{ not valid json",
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            assert_eq!(load_user_tiers_only(), Appearance::default());
        });
    }

    #[test]
    fn one_bad_field_does_not_discard_other_valid_fields() {
        use crate::appearance::NavStyle;

        let scratch = temp_dir("one-bad-field");

        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        // Valid JSON, valid types throughout — but `windowControlsStyle`
        // carries a stale/typo'd variant name that no `ChromeStyle` accepts.
        // `roundness` and `navigationStyle` are otherwise-untouched, valid
        // customizations in the very same object.
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{
                "windowControlsStyle": "traffic-light",
                "roundness": 0.3,
                "navigationStyle": "rail"
            }"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            let loaded = load();
            assert_eq!(
                loaded.window_controls_style,
                Appearance::default().window_controls_style
            );
            assert_eq!(loaded.roundness, 0.3);
            assert_eq!(loaded.navigation_style, NavStyle::Rail);
        });
    }

    /// `secondaryButtonStyle` reads its three values; an unknown one loads
    /// as flat and leaves its siblings alone.
    #[test]
    fn secondary_button_style_reads_its_values_and_an_unknown_one_as_flat() {
        use crate::appearance::SecondaryButtonStyle;

        for (value, style) in [
            ("flat", SecondaryButtonStyle::Flat),
            ("raised", SecondaryButtonStyle::Raised),
            ("glass", SecondaryButtonStyle::Glass),
        ] {
            let loaded = deserialize_tolerant(serde_json::json!({ "secondaryButtonStyle": value }));
            assert_eq!(loaded.secondary_button_style, style, "{value}");
        }
        let loaded = deserialize_tolerant(serde_json::json!({
            "secondaryButtonStyle": "neon",
            "roundness": 0.3
        }));
        assert_eq!(loaded.secondary_button_style, SecondaryButtonStyle::Flat);
        assert_eq!(loaded.roundness, 0.3);
    }

    #[test]
    fn one_bad_font_size_does_not_discard_its_siblings() {
        let scratch = temp_dir("one-bad-font-size");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{"fontSizes": {"body": 18, "caption": "huge"}}"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            let sizes = load().fonts.sizes;
            assert_eq!(sizes.body, 18.0);
            assert_eq!(sizes.caption, FontPrefs::default().sizes.caption);
        });
    }

    /// The `fontSizes` sub-fields `menu`/`windowTitle` get the same
    /// per-sub-field isolation as `body`/`caption`/`heading`/`mono` above —
    /// a bad `menu` doesn't touch `windowTitle`, or any other top-level
    /// field in the same file.
    #[test]
    fn one_bad_new_font_size_does_not_discard_its_siblings() {
        let scratch = temp_dir("one-bad-new-font-size");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{"fontSizes": {"menu": "huge", "windowTitle": 20}, "roundness": 0.3}"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            let loaded = load();
            assert_eq!(loaded.fonts.sizes.menu, FontPrefs::default().sizes.menu);
            assert_eq!(loaded.fonts.sizes.window_title, 20.0);
            assert_eq!(loaded.roundness, 0.3);
        });
    }

    /// Same isolation, one level up: a bad `fontFamilyMenu` (wrong JSON
    /// type, not a string) degrades only that one font-family key, leaving
    /// `fontFamilySmall`/`fontFamilyWindowTitle` and unrelated fields
    /// (`roundness`) exactly as the file set them.
    #[test]
    fn one_bad_font_family_role_does_not_discard_its_siblings() {
        let scratch = temp_dir("one-bad-font-family-role");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{
                "fontFamilyMenu": 42,
                "fontFamilySmall": "Noto Sans",
                "fontFamilyWindowTitle": "Noto Serif",
                "roundness": 0.3
            }"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            let loaded = load();
            assert_eq!(loaded.fonts.menu, FontPrefs::default().menu);
            assert_eq!(loaded.fonts.small, "Noto Sans");
            assert_eq!(loaded.fonts.window_title, "Noto Serif");
            assert_eq!(loaded.roundness, 0.3);
        });
    }

    /// `colorScheme` follows the generic leaf-merge/tolerant-field
    /// rule: a user-tier override sets just `colorScheme.source`, leaving
    /// `variant` to fall through to the default, and an unrecognized
    /// `variant` degrades to `TonalSpot` rather than discarding the whole
    /// object (or the sibling `source`).
    #[test]
    fn color_scheme_merges_and_degrades_per_field() {
        use crate::appearance::{ColorSchemeConfig, ColorSchemeSource, ColorSchemeVariant};

        let scratch = temp_dir("color-scheme-merge");

        let dir = scratch.path();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            set_user_value("colorScheme", serde_json::json!({"source": "wallpaper"})).unwrap();
            let loaded = load();
            assert_eq!(loaded.color_scheme.source, ColorSchemeSource::Wallpaper);
            assert_eq!(loaded.color_scheme.variant, ColorSchemeVariant::TonalSpot);

            remove_user_value("colorScheme").unwrap();
            assert_eq!(load().color_scheme, ColorSchemeConfig::default());
        });
    }

    #[test]
    fn one_bad_color_scheme_field_does_not_discard_its_sibling() {
        use crate::appearance::{ColorSchemeSource, ColorSchemeVariant};

        let scratch = temp_dir("bad-color-scheme");

        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux").join("appearance.json"),
            r#"{"colorScheme": {"source": "wallpaper", "variant": "not-a-real-variant"}}"#,
        )
        .unwrap();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            let loaded = load();
            assert_eq!(loaded.color_scheme.source, ColorSchemeSource::Wallpaper);
            assert_eq!(loaded.color_scheme.variant, ColorSchemeVariant::TonalSpot);
        });
    }

    #[test]
    fn map_legacy_layer_drops_prefix_and_maps_appearance_keys() {
        let root = serde_json::json!({
            "designSystem": {"theme": "dark", "roundness": 0.5},
            "appearance": {
                "accentColor": "#112233",
                "fontFamily": "Inter",
                "fontFamilyMono": "Fira Code",
                "motion": {"durationFast": 100},
            },
        });
        let layer = map_legacy_layer(&root);
        assert_eq!(layer["theme"], "dark");
        assert_eq!(layer["roundness"], 0.5);
        assert_eq!(layer["accentColor"], "#112233");
        assert_eq!(layer["fontFamily"], "Inter");
        assert_eq!(layer["fontFamilyMono"], "Fira Code");
        // Motion durations are explicitly NOT part of this schema.
        assert!(layer.get("motion").is_none());
    }

    /// Each boolean `hyprglass.sync.<use>` of the shell config is `glass.usage.<use>`; a value
    /// that is not a boolean, or a key that is not a use, is left out, as is the rest of
    /// `hyprglass`.
    #[test]
    fn map_legacy_layer_maps_glass_sync_onto_glass_usage() {
        let root = serde_json::json!({
            "designSystem": {"theme": "dark"},
            "hyprglass": {
                "enabled": true,
                "sync": {
                    "windows": false,
                    "hyprnuxApps": true,
                    "bar": "no",
                    "panels": null,
                    "desktop": false,
                    "other": false,
                },
            },
        });
        let layer = map_legacy_layer(&root);
        assert_eq!(layer["theme"], "dark");
        assert_eq!(
            layer["glass"],
            serde_json::json!({"usage": {"windows": false, "hyprnuxApps": true, "desktop": false}})
        );
        assert!(layer.get("hyprglass").is_none());

        for root in [
            serde_json::json!({"hyprglass": {"enabled": false}}),
            serde_json::json!({"hyprglass": {"sync": "off"}}),
            serde_json::json!({"hyprglass": {"sync": {"bar": 0}}}),
            serde_json::json!({"hyprglass": []}),
        ] {
            assert_eq!(map_legacy_layer(&root), serde_json::json!({}), "{root}");
        }
    }

    /// A legacy `hyprglass.sync` value is read as `glass.usage`, under a new-user value of the
    /// same use; a new-user tombstone falls through to the tiers beneath the legacy user.
    #[test]
    fn legacy_glass_sync_resolves_under_new_user_glass_usage() {
        let default = serde_json::json!({"glass": {"preset": "hyprnux"}});
        let legacy_user = map_legacy_layer(&serde_json::json!({
            "hyprglass": {"sync": {"windows": false, "bar": false, "desktop": false}},
        }));
        let legacy_etc = map_legacy_layer(&serde_json::json!({
            "hyprglass": {"sync": {"desktop": true}},
        }));
        let new_user = serde_json::json!({"glass": {"usage": {"bar": true, "desktop": null}}});
        let merged = merge_tiers(
            Some(&new_user),
            Some(&legacy_user),
            None,
            Some(&legacy_etc),
            &default,
        );
        assert_eq!(
            merged["glass"],
            serde_json::json!({
                "preset": "hyprnux",
                "usage": {"windows": false, "bar": true, "desktop": true},
            })
        );
        assert_eq!(
            GlassUsage::from_glass_json(&merged["glass"]),
            GlassUsage {
                windows: false,
                ..GlassUsage::default()
            }
        );
    }

    #[test]
    fn tombstone_leaf_skips_legacy_user_only() {
        let default = serde_json::json!({"theme": "system", "roundness": 1.0});
        let legacy_user = serde_json::json!({"theme": "light"});
        let new_user = serde_json::json!({"theme": null});

        let merged = merge_tiers(Some(&new_user), Some(&legacy_user), None, None, &default);
        // The legacy-user override is skipped for `theme`; `roundness`
        // (never mentioned by any override) is untouched.
        assert_eq!(merged["theme"], "system");
        assert_eq!(merged["roundness"], 1.0);
    }

    #[test]
    fn tombstone_falls_through_to_new_etc_when_present() {
        let default = serde_json::json!({"theme": "system"});
        let new_etc = serde_json::json!({"theme": "dark"});
        let legacy_user = serde_json::json!({"theme": "light"});
        let new_user = serde_json::json!({"theme": null});

        let merged = merge_tiers(
            Some(&new_user),
            Some(&legacy_user),
            Some(&new_etc),
            None,
            &default,
        );
        assert_eq!(merged["theme"], "dark");
    }

    #[test]
    fn tombstone_subtree_reverts_the_whole_object() {
        let default = serde_json::json!({"fontSizes": {"body": 14, "caption": 12}});
        let legacy_user = serde_json::json!({"fontSizes": {"body": 20, "caption": 20}});
        let new_user = serde_json::json!({"fontSizes": null});

        let merged = merge_tiers(Some(&new_user), Some(&legacy_user), None, None, &default);
        assert_eq!(merged["fontSizes"]["body"], 14);
        assert_eq!(merged["fontSizes"]["caption"], 12);
    }

    /// A tombstone on a key no tier beneath the user has removes the key
    /// instead of leaving it `null`, even when the legacy-user tier set it.
    #[test]
    fn tombstone_of_a_key_absent_beneath_removes_it() {
        let default = serde_json::json!({"glass": {"preset": "hyprnux", "apps": {}}});
        let legacy_user = serde_json::json!({"glass": {"apps": {"kitty": "clear"}}});
        let new_user = serde_json::json!({
            "glass": {"apps": {"foot": null, "kitty": null}},
            "unknownKey": null,
        });

        let merged = merge_tiers(Some(&new_user), Some(&legacy_user), None, None, &default);
        assert_eq!(merged["glass"]["apps"], serde_json::json!({}));
        assert_eq!(merged["glass"]["preset"], "hyprnux");
        assert!(merged.get("unknownKey").is_none());
    }

    /// Removing one app's glass override drops that entry from what
    /// readers of the merged value see (Settings among them), instead of
    /// leaving it `null`, and keeps the rest of the user's glass section.
    #[test]
    fn removing_one_app_glass_override_drops_the_entry() {
        let scratch = temp_dir("glass-app-tombstone");
        let dir = scratch.path();

        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            set_user_value("glass.preset", serde_json::json!("frosted")).unwrap();
            set_user_value("glass.apps.foot", serde_json::json!("clear")).unwrap();
            assert_eq!(
                load().glass_looks.apps.get("foot").map(String::as_str),
                Some("clear")
            );

            remove_user_value("glass.apps.foot").unwrap();
            assert_eq!(effective_value()["glass"]["apps"], serde_json::json!({}));
            assert_eq!(effective_value()["glass"]["preset"], "frosted");
            let looks = load().glass_looks;
            assert_eq!(looks.default.as_deref(), Some("frosted"));
            assert!(looks.apps.is_empty());
        });
    }

    #[test]
    fn precedence_order_new_user_wins_over_everything() {
        let default = serde_json::json!({"theme": "system"});
        let legacy_etc = serde_json::json!({"theme": "dark"});
        let new_etc = serde_json::json!({"theme": "light"});
        let legacy_user = serde_json::json!({"theme": "dark"});
        let new_user = serde_json::json!({"theme": "light"});

        let merged = merge_tiers(
            Some(&new_user),
            Some(&legacy_user),
            Some(&new_etc),
            Some(&legacy_etc),
            &default,
        );
        assert_eq!(merged["theme"], "light");
    }

    /// Runs `hyprnux-ui/docs/appearance-merge-vectors.json` — kept under
    /// `hyprnux-ui` rather than this crate's own `docs/` since
    /// `hyprnux-settings` includes the same file by a hardcoded relative
    /// path from its own source tree; never duplicate it. The same file the
    /// shell's QML loader runs — against [`merge_tiers`] (legacy tiers
    /// key-mapped first, exactly as [`effective_value`] does for real
    /// files), or, for a vector marked `"system": true`, against the public
    /// [`merge_system_tiers`] with the vector's RAW `legacyEtc`
    /// handed straight through (the two user tiers ignored entirely,
    /// `newEtc`'s tombstones skipping `legacyEtc` rather than `legacyUser`)
    /// — proving the public pure API itself against these vectors, not just
    /// the private `merge_with_tombstone_tier` engine it's built from. See
    /// that file's own top-level comment for the vector shape.
    #[test]
    fn merge_vectors_match_expected() {
        #[derive(serde::Deserialize)]
        struct VectorFile {
            vectors: Vec<Vector>,
        }
        #[derive(serde::Deserialize)]
        struct Vector {
            name: String,
            #[serde(default)]
            system: bool,
            tiers: VectorTiers,
            expected: Value,
        }
        #[derive(serde::Deserialize)]
        struct VectorTiers {
            #[serde(rename = "newUser")]
            new_user: Option<Value>,
            #[serde(rename = "legacyUser")]
            legacy_user: Option<Value>,
            #[serde(rename = "newEtc")]
            new_etc: Option<Value>,
            #[serde(rename = "legacyEtc")]
            legacy_etc: Option<Value>,
            default: Value,
        }

        let text = include_str!("../../../hyprnux-ui/docs/appearance-merge-vectors.json");
        let file: VectorFile = serde_json::from_str(text).expect("vectors file is valid JSON");
        assert!(!file.vectors.is_empty(), "vectors file must not be empty");

        for vector in file.vectors {
            let legacy_user = vector.tiers.legacy_user.as_ref().map(map_legacy_layer);
            let result = if vector.system {
                // Exercises the public API directly, RAW `legacyEtc` and
                // all — proving `merge_system_tiers` against the same
                // vectors the shell's own loader runs, not just its private
                // `merge_with_tombstone_tier` engine.
                merge_system_tiers(
                    vector.tiers.new_etc.as_ref(),
                    vector.tiers.legacy_etc.as_ref(),
                    &vector.tiers.default,
                )
            } else {
                let legacy_etc = vector.tiers.legacy_etc.as_ref().map(map_legacy_layer);
                merge_tiers(
                    vector.tiers.new_user.as_ref(),
                    legacy_user.as_ref(),
                    vector.tiers.new_etc.as_ref(),
                    legacy_etc.as_ref(),
                    &vector.tiers.default,
                )
            };
            assert_eq!(
                result, vector.expected,
                "merge vector {:?} did not match its expected value",
                vector.name
            );
        }
    }

    #[test]
    fn with_value_sets_a_top_level_key_and_preserves_siblings() {
        let doc = serde_json::json!({"theme": "dark", "roundness": 1.0});
        let result = with_value(doc, "roundness", serde_json::json!(0.5));
        assert_eq!(result["theme"], "dark");
        assert_eq!(result["roundness"], 0.5);
    }

    #[test]
    fn with_value_creates_intermediate_objects_for_a_dotted_key() {
        let result = with_value(
            serde_json::json!({}),
            "fontSizes.body",
            serde_json::json!(18),
        );
        assert_eq!(result["fontSizes"]["body"], 18);
    }

    #[test]
    fn with_value_preserves_sibling_leaves_at_every_level() {
        let doc = serde_json::json!({
            "fontSizes": {"body": 14, "caption": 12},
            "roundness": 1.0,
        });
        let result = with_value(doc, "fontSizes.body", serde_json::json!(20));
        assert_eq!(result["fontSizes"]["body"], 20);
        assert_eq!(result["fontSizes"]["caption"], 12);
        assert_eq!(result["roundness"], 1.0);
    }

    #[test]
    fn with_value_null_stores_a_literal_tombstone() {
        let result = with_value(serde_json::json!({"theme": "dark"}), "theme", Value::Null);
        assert!(result["theme"].is_null());
    }

    #[test]
    fn with_value_replaces_a_non_object_parent_cleanly() {
        // `background` starts out as a stray scalar (malformed, or simply
        // never an object to begin with) — setting a dotted leaf under it
        // discards the scalar and starts a fresh object there rather than
        // merging into, or erroring over, a value that was never an object.
        let doc = serde_json::json!({"background": "oops-not-an-object", "theme": "dark"});
        let result = with_value(doc, "background.alpha", serde_json::json!(0.5));
        assert_eq!(result["background"], serde_json::json!({"alpha": 0.5}));
        assert_eq!(result["theme"], "dark");
    }

    #[test]
    fn with_value_replaces_a_non_object_root_cleanly() {
        let result = with_value(Value::Null, "theme", serde_json::json!("dark"));
        assert_eq!(result, serde_json::json!({"theme": "dark"}));
    }

    #[test]
    fn system_reset_writes_a_tombstone_null() {
        let doc = serde_json::json!({"theme": "dark", "roundness": 0.5});
        let result = system_reset(doc, "theme");
        assert!(result["theme"].is_null());
        assert_eq!(result["roundness"], 0.5);
    }

    /// [`system_effective_value`]'s own resolution reads real, hardcoded
    /// `/etc` paths (see this module's doc — unlike the user tiers, they
    /// aren't `XDG_CONFIG_HOME`-relative, so there's no safe way to point
    /// them at a throwaway temp dir the way every other test in this module
    /// does). Its algorithm is [`merge_with_tombstone_tier`] applied to
    /// `(new_etc, legacy_etc, [], default)` — exactly what these tests
    /// exercise directly, the same way [`merge_tiers`]'s own tombstone
    /// tests above exercise its algorithm without touching a real file.
    #[test]
    fn system_effective_value_new_etc_overrides_default() {
        let default = serde_json::json!({"theme": "system", "roundness": 1.0});
        let new_etc = serde_json::json!({"theme": "dark"});

        let merged = merge_with_tombstone_tier(Some(&new_etc), None, &[], &default);
        assert_eq!(merged["theme"], "dark");
        assert_eq!(merged["roundness"], 1.0);
    }

    #[test]
    fn system_effective_value_legacy_etc_mapped_fills_in_untouched_keys() {
        let default = serde_json::json!({
            "roundness": 1.0,
            "windowControlsStyle": "handle",
        });
        let legacy_etc_raw = serde_json::json!({
            "designSystem": {"windowControlsStyle": "dots"},
        });
        let legacy_etc = map_legacy_layer(&legacy_etc_raw);
        let new_etc = serde_json::json!({"roundness": 0.5});

        let merged = merge_with_tombstone_tier(Some(&new_etc), Some(&legacy_etc), &[], &default);
        assert_eq!(merged["roundness"], 0.5);
        assert_eq!(merged["windowControlsStyle"], "dots");
    }

    #[test]
    fn system_effective_value_tombstone_skips_legacy_etc_reverts_to_default() {
        let default = serde_json::json!({"theme": "system"});
        let legacy_etc_raw = serde_json::json!({"designSystem": {"theme": "light"}});
        let legacy_etc = map_legacy_layer(&legacy_etc_raw);
        let new_etc = serde_json::json!({"theme": null});

        let merged = merge_with_tombstone_tier(Some(&new_etc), Some(&legacy_etc), &[], &default);
        assert_eq!(merged["theme"], "system");
    }

    #[test]
    fn merge_system_tiers_treats_non_object_tiers_as_absent() {
        let default = serde_json::json!({"theme": "system", "roundness": 1.0});
        let stray = serde_json::json!("not an object");
        let merged = merge_system_tiers(Some(&stray), Some(&stray), &default);
        assert_eq!(merged, default);
    }

    // The `desktop_sync_vectors_match_typography_derive` test (checking
    // `deserialize_tolerant` against `hyprnux-desktop-sync`'s vectors AND
    // `crate::tokens::Typography::derive`) lives in `hyprnux-ui`'s own
    // `appearance.rs` test module: it inherently spans both crates, since
    // `Typography` lives in `hyprnux-ui` — see that test's doc there.
    // `deserialize_tolerant` is `pub` (above) so it can reach it.

    /// With no home folder known, the user tiers have no place: no path,
    /// not read (a user file the cascade read a moment before stops
    /// counting), and every user writer refuses with `NotFound` before
    /// touching anything.
    #[test]
    fn with_no_home_the_user_tiers_have_no_place() {
        let scratch = temp_dir("no-home");
        let dir = scratch.path();
        std::fs::create_dir_all(dir.join("hyprnux")).unwrap();
        std::fs::write(
            dir.join("hyprnux/appearance.json"),
            r#"{"theme": "a-user-only-theme"}"#,
        )
        .unwrap();
        with_env(&[("XDG_CONFIG_HOME", dir.to_str().unwrap())], || {
            assert_eq!(effective_value()["theme"], "a-user-only-theme");
            crate::xdg::without_home(|| {
                assert_eq!(config_home(), None);
                assert_eq!(user_path(), None);
                assert_eq!(legacy_user_path(), None);
                assert_eq!(tier_paths(), [legacy_system_path(), system_path()]);
                assert_ne!(effective_value()["theme"], "a-user-only-theme");

                let refused = [
                    set_user_value("theme", Value::String("dark".into())),
                    remove_user_value("theme"),
                ];
                for result in refused {
                    let error = result.unwrap_err();
                    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
                    assert!(error.to_string().contains("no home folder"), "{error}");
                }
            });
        });
        // The user's own file is untouched.
        assert_eq!(
            std::fs::read_to_string(dir.join("hyprnux/appearance.json")).unwrap(),
            r#"{"theme": "a-user-only-theme"}"#
        );
    }

    /// The `/tmp` stand-in for an unknown home is gone for good, and no
    /// path in this crate's code falls back to a shared folder: another
    /// account can prepare one (preferences read, a blocking fifo, a
    /// planted link).
    #[test]
    fn no_shared_folder_stands_in_for_an_unknown_home() {
        let gone = concat!("UNKNOWN", "_HOME");
        let tmp = concat!("\"/", "tmp");
        let mut folders = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(!text.contains(gone), "{} names {gone}", path.display());
                for line in text.lines() {
                    let code = line.trim_start();
                    assert!(
                        code.starts_with("//") || !code.contains(tmp),
                        "{}: {line}",
                        path.display()
                    );
                }
            }
        }
    }
}
