//! The icon lookup: an `Icon=` value to the bytes of one PNG or SVG
//! file, following the freedesktop icon theme spec. Nothing is drawn
//! here: [`crate::render_bounded`] turns a [`ResolvedIcon`] into a small
//! bitmap. Run it off the UI thread.
//!
//! **Order.** An absolute `Icon=` is used when it is a PNG or SVG file.
//! Otherwise the name is looked up in the active icon theme, then its
//! `Inherits` chain (depth first, each theme once), then `hicolor`, then
//! loose in each base folder and `/usr/share/pixmaps`. In each theme the
//! folders made for the asked size win; failing that, the closest size
//! at or above it, else the largest below (a picker scales down cleanly,
//! never up). Sizes are pixels: a `Scale=2` folder of `Size=20` counts as
//! 40. PNG comes before SVG in one folder, as the spec lists them.
//!
//! **Bounds.** A theme name (the active one, or one named by `Inherits`)
//! is a single folder name: no `/`, no `..`. `Inherits` is followed at
//! most [`MAX_INHERIT_DEPTH`] deep and [`MAX_THEMES`] themes in all, each
//! once, so a cycle ends. `index.theme` is read up to
//! [`MAX_INDEX_THEME_BYTES`], and at most [`MAX_DIRECTORIES`] of its
//! folders count. Symlinks are followed, but only a regular file is ever
//! read, opened once without blocking: a PNG up to [`MAX_PNG_BYTES`] that
//! starts with the PNG signature, an SVG up to [`MAX_SVG_BYTES`].
//!
//! **Cache.** A resolver lives for one scan ([`IconSource::resolver`]):
//! the theme chain is read again and nothing found earlier is kept, so an
//! icon or theme installed later shows up at the next scan. Within the
//! scan, answers are cached by (name, size) and one file's bytes are
//! shared by every entry and size that picked it.
//!
//! **Watched.** [`IconResolver::folders`] lists the folders an icon could
//! appear in (the chain's theme folders in every base, the folders for
//! the sizes drawn, the loose folders), for the caller's watch.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// The largest PNG read.
pub const MAX_PNG_BYTES: u64 = 1 << 20;
/// The largest SVG read: an icon's SVG is a few KiB, a bigger one is
/// refused rather than parsed.
pub const MAX_SVG_BYTES: u64 = 512 * 1024;
/// How deep `Inherits` is followed from the active theme.
pub const MAX_INHERIT_DEPTH: usize = 8;
/// How many themes the chain holds at most, `hicolor` included.
pub const MAX_THEMES: usize = 16;
/// How many of one `index.theme`'s folders count (Papirus lists ~210).
pub const MAX_DIRECTORIES: usize = 1024;
/// The largest `index.theme` read (the cap of a `.desktop` file: a few
/// tens of KiB at most in real themes).
pub const MAX_INDEX_THEME_BYTES: u64 = 256 * 1024;
/// How many (name, size) answers are kept before the cache starts over.
const MAX_CACHE: usize = 8192;
/// The spec's fallback theme, always last in the chain.
const HICOLOR: &str = "hicolor";
/// The loose-icon folder of the spec's fallback lookup.
pub const PIXMAPS: &str = "/usr/share/pixmaps";

/// One icon file's bytes, as read and checked.
#[derive(Clone, PartialEq, Eq)]
pub enum ResolvedIcon {
    /// A PNG file's bytes (they start with the PNG signature).
    Png(Arc<[u8]>),
    /// An SVG file's bytes, not parsed yet.
    Svg(Arc<[u8]>),
    /// A JPEG XL file's bytes and the side they must have (the `jxl`
    /// feature). Never made by the theme lookup: a caller that read the
    /// file itself builds it ([`crate::JxlIcon::new`]).
    #[cfg(feature = "jxl")]
    Jxl(crate::JxlIcon),
}

impl ResolvedIcon {
    /// The file's bytes, shared by every lookup that picked the file.
    pub fn bytes(&self) -> &Arc<[u8]> {
        match self {
            ResolvedIcon::Png(bytes) | ResolvedIcon::Svg(bytes) => bytes,
            #[cfg(feature = "jxl")]
            ResolvedIcon::Jxl(icon) => icon.bytes(),
        }
    }
}

impl std::fmt::Debug for ResolvedIcon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            ResolvedIcon::Png(_) => "Png",
            ResolvedIcon::Svg(_) => "Svg",
            #[cfg(feature = "jxl")]
            ResolvedIcon::Jxl(_) => "Jxl",
        };
        write!(f, "{kind}({} bytes)", self.bytes().len())
    }
}

/// The two file kinds read, in the spec's order within one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    Svg,
}

const KINDS: [(Kind, &str); 2] = [(Kind::Png, "png"), (Kind::Svg, "svg")];

/// An `index.theme` folder's `Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SizeType {
    Fixed,
    Scalable,
    Threshold,
}

/// One folder of a theme, its sizes already in pixels (`Scale` applied).
#[derive(Debug, Clone)]
struct SubDir {
    path: PathBuf,
    kind: SizeType,
    size: u32,
    min: u32,
    max: u32,
    threshold: u32,
}

impl SubDir {
    /// The spec's `DirectoryMatchesSize`, in pixels.
    fn matches(&self, size: u32) -> bool {
        match self.kind {
            SizeType::Fixed => self.size == size,
            SizeType::Scalable => (self.min..=self.max).contains(&size),
            SizeType::Threshold => (self.size.saturating_sub(self.threshold)
                ..=self.size + self.threshold)
                .contains(&size),
        }
    }

    /// The pixel range this folder's icons are drawn at, best to worst
    /// fit for `size`: `(false, distance)` when it reaches `size` or more,
    /// `(true, distance)` when it stays below. The spec's
    /// `DirectorySizeDistance`, with "at or above" first.
    fn rank(&self, size: u32) -> (bool, u32) {
        let (low, high) = match self.kind {
            SizeType::Fixed => (self.size, self.size),
            SizeType::Scalable => (self.min, self.max),
            SizeType::Threshold => (
                self.size.saturating_sub(self.threshold),
                self.size + self.threshold,
            ),
        };
        if high < size {
            (true, size - high)
        } else {
            (false, low.saturating_sub(size))
        }
    }
}

/// Where one scan's icons come from: the theme, the base folders and the
/// loose ones. Each scan builds its own [`IconResolver`] from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSource {
    /// The active icon theme's folder name.
    pub theme: String,
    /// The icon base folders, highest priority first.
    pub bases: Vec<PathBuf>,
    /// The loose-icon folders, searched after the bases.
    pub pixmaps: Vec<PathBuf>,
}

impl IconSource {
    /// Icon theme `theme` over the spec's base folders: `<home>/.icons`,
    /// then `icons/` in each of `data_dirs` (the data home first, then
    /// every data folder, in priority order), then [`PIXMAPS`]. Reads no
    /// environment: the caller passes the folders.
    pub fn standard<'a>(
        theme: &str,
        home: Option<&Path>,
        data_dirs: impl IntoIterator<Item = &'a Path>,
    ) -> Self {
        Self {
            theme: theme.to_string(),
            bases: home
                .map(|home| home.join(".icons"))
                .into_iter()
                .chain(data_dirs.into_iter().map(|dir| dir.join("icons")))
                .collect(),
            pixmaps: vec![PathBuf::from(PIXMAPS)],
        }
    }

    /// A fresh resolver: the theme chain read now, an empty cache.
    pub fn resolver(&self) -> IconResolver {
        IconResolver::new(&self.theme, self.bases.clone(), self.pixmaps.clone())
    }
}

/// One theme of the chain.
#[derive(Debug)]
struct Theme {
    /// `<base>/<name>` for every base folder that has it, in base order.
    roots: Vec<PathBuf>,
    dirs: Vec<SubDir>,
    inherits: Vec<String>,
}

/// The icon lookup for one active theme, for one scan
/// ([`IconSource::resolver`], or [`Self::new`] over fixture folders).
pub struct IconResolver {
    themes: Vec<Theme>,
    /// Every valid theme name the chain named, found or not (so a theme
    /// installed later is watched for), in chain order.
    names: Vec<String>,
    bases: Vec<PathBuf>,
    pixmaps: Vec<PathBuf>,
    /// The spec's loose-icon folders: each base folder, then pixmaps.
    loose: Vec<PathBuf>,
    cache: HashMap<(String, u32), Option<ResolvedIcon>>,
    files: HashMap<PathBuf, ResolvedIcon>,
}

impl IconResolver {
    /// The resolver of `theme` over the icon base folders `bases`
    /// (highest priority first) and the loose-icon folders `pixmaps`
    /// (searched after the bases). An invalid theme name leaves only
    /// `hicolor`.
    pub fn new(theme: &str, bases: Vec<PathBuf>, pixmaps: Vec<PathBuf>) -> Self {
        let mut chain = Chain {
            bases: &bases,
            seen: HashSet::new(),
            names: Vec::new(),
            themes: Vec::new(),
        };
        chain.visit(theme, 0);
        chain.visit(HICOLOR, 0);
        let loose = bases.iter().chain(&pixmaps).cloned().collect();
        Self {
            themes: chain.themes,
            names: chain.names,
            bases,
            pixmaps,
            loose,
            cache: HashMap::new(),
            files: HashMap::new(),
        }
    }

    /// The folders a new icon for `sizes` could land in, for the watch:
    /// each base folder and loose folder; each chain theme's folder in
    /// every base, found or not (a missing one is followed down until it
    /// appears); and in each found theme, the folders that `sizes` look in
    /// first (the size's own, else the closest). Only existing size
    /// folders are listed: one made later shows up in its theme's folder.
    pub fn folders(&self, sizes: &[u32]) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.bases.clone();
        out.extend(self.pixmaps.iter().cloned());
        for name in &self.names {
            out.extend(self.bases.iter().map(|base| base.join(name)));
        }
        for theme in &self.themes {
            let first = |size: u32| -> Vec<&SubDir> {
                let matching: Vec<&SubDir> =
                    theme.dirs.iter().filter(|dir| dir.matches(size)).collect();
                if !matching.is_empty() {
                    return matching;
                }
                let best = theme.dirs.iter().map(|dir| dir.rank(size)).min();
                theme
                    .dirs
                    .iter()
                    .filter(|dir| Some(dir.rank(size)) == best)
                    .collect()
            };
            for size in sizes {
                for dir in first(*size) {
                    for root in &theme.roots {
                        let folder = root.join(&dir.path);
                        if folder.is_dir() {
                            out.push(folder);
                        }
                    }
                }
            }
        }
        let mut seen = HashSet::new();
        out.retain(|folder| seen.insert(folder.clone()));
        out
    }

    /// `icon` (an `Icon=` value) at `size` pixels: see the module doc.
    pub fn resolve(&mut self, icon: &str, size: u32) -> Option<ResolvedIcon> {
        let key = (icon.to_string(), size);
        if let Some(found) = self.cache.get(&key) {
            return found.clone();
        }
        let found = self.lookup(icon, size);
        if self.cache.len() >= MAX_CACHE {
            self.cache.clear();
            self.files.clear();
        }
        self.cache.insert(key, found.clone());
        found
    }

    fn lookup(&mut self, icon: &str, size: u32) -> Option<ResolvedIcon> {
        let Self {
            themes,
            loose,
            files,
            ..
        } = self;
        let path = Path::new(icon);
        if path.is_absolute() {
            let ext = path.extension()?.to_str()?.to_ascii_lowercase();
            let (kind, _) = KINDS.iter().find(|(_, name)| *name == ext)?;
            return load(files, path, *kind);
        }
        let name = strip_extension(icon);
        if !is_single_name(name) {
            return None;
        }
        themes
            .iter()
            .find_map(|theme| lookup_in(files, theme, name, size))
            .or_else(|| {
                loose.iter().find_map(|dir| {
                    KINDS.iter().find_map(|(kind, ext)| {
                        load(files, &dir.join(format!("{name}.{ext}")), *kind)
                    })
                })
            })
    }
}

/// The spec's `LookupIcon` in one theme, with the "at or above" rank.
fn lookup_in(
    files: &mut HashMap<PathBuf, ResolvedIcon>,
    theme: &Theme,
    name: &str,
    size: u32,
) -> Option<ResolvedIcon> {
    let candidates = |dir: &SubDir| -> Vec<(PathBuf, Kind)> {
        let folders = theme.roots.iter().map(|root| root.join(&dir.path));
        folders
            .flat_map(|folder| {
                KINDS
                    .iter()
                    .map(move |(kind, ext)| (folder.join(format!("{name}.{ext}")), *kind))
            })
            .collect()
    };
    for dir in theme.dirs.iter().filter(|dir| dir.matches(size)) {
        for (path, kind) in candidates(dir) {
            if let Some(found) = load(files, &path, kind) {
                return Some(found);
            }
        }
    }
    let mut ranked: Vec<((bool, u32), PathBuf, Kind)> = theme
        .dirs
        .iter()
        .filter(|dir| !dir.matches(size))
        .flat_map(|dir| {
            candidates(dir)
                .into_iter()
                .map(move |(path, kind)| (dir.rank(size), path, kind))
        })
        .filter(|(_, path, _)| path.is_file())
        .collect();
    // Stable: equal ranks keep the theme's own folder order.
    ranked.sort_by_key(|(rank, _, _)| *rank);
    ranked
        .into_iter()
        .find_map(|(_, path, kind)| load(files, &path, kind))
}

/// `path` read and checked as `kind`, through the per-file cache.
fn load(
    files: &mut HashMap<PathBuf, ResolvedIcon>,
    path: &Path,
    kind: Kind,
) -> Option<ResolvedIcon> {
    if let Some(found) = files.get(path) {
        return Some(found.clone());
    }
    let cap = match kind {
        Kind::Png => MAX_PNG_BYTES,
        Kind::Svg => MAX_SVG_BYTES,
    };
    let bytes = read_regular(path, cap)?;
    let found = match kind {
        Kind::Png if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => ResolvedIcon::Png(bytes.into()),
        Kind::Png => return None,
        Kind::Svg => ResolvedIcon::Svg(bytes.into()),
    };
    files.insert(path.to_path_buf(), found.clone());
    Some(found)
}

/// The `Inherits` walk [`IconResolver::new`] runs.
struct Chain<'a> {
    bases: &'a [PathBuf],
    seen: HashSet<String>,
    names: Vec<String>,
    themes: Vec<Theme>,
}

impl Chain<'_> {
    fn visit(&mut self, name: &str, depth: usize) {
        if depth > MAX_INHERIT_DEPTH
            || self.themes.len() >= MAX_THEMES
            || !is_single_name(name)
            || !self.seen.insert(name.to_string())
        {
            return;
        }
        self.names.push(name.to_string());
        let Some(theme) = read_theme(self.bases, name) else {
            return;
        };
        let parents = theme.inherits.clone();
        self.themes.push(theme);
        for parent in parents {
            self.visit(&parent, depth + 1);
        }
    }
}

/// Theme `name` over `bases`: its folders in every base, its
/// `index.theme` from the first that has one.
fn read_theme(bases: &[PathBuf], name: &str) -> Option<Theme> {
    let roots: Vec<PathBuf> = bases
        .iter()
        .map(|base| base.join(name))
        .filter(|root| root.is_dir())
        .collect();
    let text = roots.iter().find_map(|root| {
        let bytes = read_regular(&root.join("index.theme"), MAX_INDEX_THEME_BYTES)?;
        String::from_utf8(bytes).ok()
    })?;
    let groups = parse_ini(&text);
    let theme = groups.get("Icon Theme")?;
    let list = |key: &str| -> Vec<String> {
        theme
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut seen = HashSet::new();
    let dirs = list("Directories")
        .into_iter()
        .chain(list("ScaledDirectories"))
        .filter(|dir| is_relative_folder(dir) && seen.insert(dir.clone()))
        .take(MAX_DIRECTORIES)
        .filter_map(|dir| sub_dir(&dir, groups.get(dir.as_str())?))
        .collect();
    Some(Theme {
        roots,
        dirs,
        inherits: list("Inherits"),
    })
}

/// One `[<dir>]` group: `Size` is required; `Scale` defaults to 1, `Type`
/// to `Threshold`, `MinSize`/`MaxSize` to `Size`, `Threshold` to 2.
fn sub_dir(path: &str, group: &HashMap<String, String>) -> Option<SubDir> {
    let number = |key: &str| group.get(key).and_then(|value| value.parse::<u32>().ok());
    let size = number("Size").filter(|size| (1..=4096).contains(size))?;
    let scale = number("Scale").unwrap_or(1).clamp(1, 16);
    let kind = match group.get("Type").map(String::as_str) {
        Some("Fixed") => SizeType::Fixed,
        Some("Scalable") => SizeType::Scalable,
        _ => SizeType::Threshold,
    };
    let pixels = |value: u32| value.min(4096) * scale;
    Some(SubDir {
        path: PathBuf::from(path),
        kind,
        size: pixels(size),
        min: pixels(number("MinSize").unwrap_or(size)),
        max: pixels(number("MaxSize").unwrap_or(size)),
        threshold: pixels(number("Threshold").unwrap_or(2)),
    })
}

/// An INI text's groups, each key's last value winning. Comments and
/// lines outside a group are skipped.
fn parse_ini(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut group: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = Some(name.to_string());
            continue;
        }
        if let (Some(group), Some((key, value))) = (&group, line.split_once('=')) {
            groups
                .entry(group.clone())
                .or_default()
                .insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    groups
}

/// A theme or icon name that names one folder entry: not empty, no `/`,
/// no `..`, no control character.
fn is_single_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && !name.contains('/')
        && !name.contains("..")
        && !name.chars().any(char::is_control)
}

/// An `index.theme` folder entry that stays inside its theme.
fn is_relative_folder(dir: &str) -> bool {
    !dir.chars().any(char::is_control)
        && Path::new(dir)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// `name` without a trailing `.png`/`.svg`/`.xpm`: some entries write
/// one, which the spec's names never carry.
fn strip_extension(name: &str) -> &str {
    [".png", ".svg", ".xpm"]
        .iter()
        .find_map(|ext| name.strip_suffix(ext))
        .unwrap_or(name)
}

/// `path` opened once, never blocking (`O_NONBLOCK`: a FIFO can't hang
/// the caller), and read from that handle: `None` unless it is (or a
/// symlink resolves to) a regular file of at most `cap` bytes. Keep its
/// checks the same as its twin, `read_regular` in hyprnux-settings'
/// `src/apps/entry.rs` (which also returns the metadata).
fn read_regular(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > cap {
        return None;
    }
    let mut bytes = Vec::new();
    File::take(file, cap + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > cap {
        return None;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixtures;

    /// A picker's icon size, in pixels (also drawn at twice that).
    const SIZE: u32 = 20;

    fn resolver(theme: &str) -> IconResolver {
        IconResolver::new(
            theme,
            vec![fixtures().join("icons")],
            vec![fixtures().join("pixmaps")],
        )
    }

    /// The bytes of fixture `relative`, to compare with what was picked.
    fn bytes(relative: &str) -> Vec<u8> {
        std::fs::read(fixtures().join(relative)).unwrap()
    }

    fn png(found: Option<ResolvedIcon>) -> Vec<u8> {
        match found {
            Some(ResolvedIcon::Png(bytes)) => bytes.to_vec(),
            other => panic!("expected a PNG, got {other:?}"),
        }
    }

    fn svg(found: Option<ResolvedIcon>) -> Vec<u8> {
        match found {
            Some(ResolvedIcon::Svg(bytes)) => bytes.to_vec(),
            other => panic!("expected an SVG, got {other:?}"),
        }
    }

    #[test]
    fn an_absolute_png_or_svg_is_used_as_it_is() {
        let mut icons = resolver("Active");
        let file = fixtures().join("icons/hicolor/48x48/apps/hicolor-only.png");
        assert_eq!(
            png(icons.resolve(file.to_str().unwrap(), SIZE)),
            bytes("icons/hicolor/48x48/apps/hicolor-only.png")
        );
        let file = fixtures().join("icons/hicolor/scalable/apps/vector.svg");
        assert_eq!(
            svg(icons.resolve(file.to_str().unwrap(), SIZE)),
            bytes("icons/hicolor/scalable/apps/vector.svg")
        );
        for refused in [
            "icons/Active/index.theme",
            "icons/hicolor/48x48/apps/missing.png",
            "icons/hicolor/48x48/apps",
            // `.png`, but not a PNG.
            "icons/Base/32x32/apps/hicolor-only.png",
        ] {
            let path = fixtures().join(refused);
            assert_eq!(
                icons.resolve(path.to_str().unwrap(), SIZE),
                None,
                "{refused}"
            );
        }
    }

    #[test]
    fn the_active_theme_s_folder_for_the_size_wins() {
        let mut icons = resolver("Active");
        assert_eq!(
            svg(icons.resolve("themed", 20)),
            bytes("icons/Active/20x20/apps/themed.svg")
        );
        // A `Threshold` folder (the default type) takes 2 px either way.
        assert_eq!(
            svg(icons.resolve("themed", 22)),
            bytes("icons/Active/20x20/apps/themed.svg")
        );
        // `Scale=2` of `Size=20`: the 40 px icon.
        assert_eq!(
            png(icons.resolve("themed", 40)),
            bytes("icons/Active/20x20@2/apps/themed.png")
        );
        // A `.png` written in `Icon=` is the same name.
        assert_eq!(
            png(icons.resolve("themed.png", 40)),
            bytes("icons/Active/20x20@2/apps/themed.png")
        );
    }

    #[test]
    fn inherits_then_hicolor_then_the_loose_folders() {
        let mut icons = resolver("Active");
        // Active has none: Base, its parent.
        assert_eq!(
            png(icons.resolve("inherited", 32)),
            bytes("icons/Base/32x32/apps/inherited.png")
        );
        // Base's own `hicolor-only.png` is not a PNG: skipped, and
        // hicolor's 48 px one is next (at or above 40).
        assert_eq!(
            png(icons.resolve("hicolor-only", 40)),
            bytes("icons/hicolor/48x48/apps/hicolor-only.png")
        );
        assert_eq!(
            svg(icons.resolve("vector", SIZE)),
            bytes("icons/hicolor/scalable/apps/vector.svg")
        );
        assert_eq!(
            png(icons.resolve("pixmap-only", SIZE)),
            bytes("pixmaps/pixmap-only.png")
        );
        assert_eq!(icons.resolve("missing", SIZE), None);
        assert_eq!(icons.resolve("", SIZE), None);
    }

    /// Base offers 16, 32 and 64: the closest at or above wins, even when
    /// one below is nearer, and only past the largest does it go below.
    #[test]
    fn the_closest_size_at_or_above_wins() {
        let mut icons = resolver("Base");
        let sized = |px: u32| bytes(&format!("icons/Base/{px}x{px}/apps/sized.png"));
        assert_eq!(png(icons.resolve("sized", 20)), sized(32));
        assert_eq!(png(icons.resolve("sized", 40)), sized(64));
        assert_eq!(png(icons.resolve("sized", 16)), sized(16));
        assert_eq!(png(icons.resolve("sized", 8)), sized(16));
        assert_eq!(png(icons.resolve("sized", 100)), sized(64));
    }

    #[test]
    fn a_cycle_in_inherits_ends() {
        let mut icons = resolver("Loop1");
        assert_eq!(icons.themes.len(), 3, "Loop1, Loop2, hicolor: each once");
        assert_eq!(
            png(icons.resolve("cyclic", 24)),
            bytes("icons/Loop2/24x24/apps/cyclic.png")
        );
        assert_eq!(icons.resolve("missing", 24), None);
    }

    #[test]
    fn inherits_is_followed_only_so_deep() {
        let dir = crate::testing::test_dir("icons-deep");
        let theme = |name: &str, parent: &str| {
            let root = dir.path().join(name);
            std::fs::create_dir_all(root.join("20/apps")).unwrap();
            std::fs::write(
                root.join("index.theme"),
                format!(
                    "[Icon Theme]\nInherits={parent}\nDirectories=20/apps\n[20/apps]\nSize=20\n"
                ),
            )
            .unwrap();
            root
        };
        for depth in 0..=MAX_INHERIT_DEPTH + 1 {
            theme(&format!("T{depth}"), &format!("T{}", depth + 1));
        }
        let last = format!("T{}", MAX_INHERIT_DEPTH);
        let beyond = format!("T{}", MAX_INHERIT_DEPTH + 1);
        std::fs::copy(
            fixtures().join("pixmaps/pixmap-only.png"),
            dir.path().join(&last).join("20/apps/deepest.png"),
        )
        .unwrap();
        std::fs::copy(
            fixtures().join("pixmaps/pixmap-only.png"),
            dir.path().join(&beyond).join("20/apps/too-deep.png"),
        )
        .unwrap();
        let mut icons = IconResolver::new("T0", vec![dir.path().to_path_buf()], Vec::new());
        assert!(icons.resolve("deepest", 20).is_some(), "{last} is reached");
        assert_eq!(icons.resolve("too-deep", 20), None, "{beyond} is not");
    }

    #[test]
    fn a_hostile_theme_or_icon_name_reads_nothing_outside() {
        for theme in [
            "../icons/Active",
            "Active/../Active",
            "..",
            ".",
            "",
            "Act\nive",
        ] {
            let mut icons = resolver(theme);
            assert_eq!(icons.themes.len(), 1, "{theme:?}: hicolor alone");
            assert_eq!(icons.resolve("themed", 20), None, "{theme:?}");
            assert!(icons.resolve("vector", 20).is_some(), "{theme:?}");
        }
        let mut icons = resolver("Active");
        for name in [
            "../Base/32x32/apps/inherited",
            "32x32/apps/inherited",
            "..",
            "a\0b",
        ] {
            assert_eq!(icons.resolve(name, 32), None, "{name:?}");
        }
    }

    /// An `Inherits` or folder entry that climbs out is skipped, and the
    /// rest of the theme still counts.
    #[test]
    fn a_hostile_index_theme_stays_inside() {
        let dir = crate::testing::test_dir("icons-hostile-index");
        let root = dir.path().join("Evil");
        std::fs::create_dir_all(root.join("20/apps")).unwrap();
        std::fs::write(
            root.join("index.theme"),
            "[Icon Theme]\nInherits=../outside,/etc\nDirectories=../../outside,/etc,20/apps\n\
             [../../outside]\nSize=20\n[/etc]\nSize=20\n[20/apps]\nSize=20\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("outside")).unwrap();
        std::fs::copy(
            fixtures().join("pixmaps/pixmap-only.png"),
            dir.path().join("outside/escaped.png"),
        )
        .unwrap();
        let mut icons = IconResolver::new("Evil", vec![dir.path().to_path_buf()], Vec::new());
        assert_eq!(icons.themes.len(), 1, "no parent followed, no hicolor here");
        assert_eq!(icons.themes[0].dirs.len(), 1, "only 20/apps");
        assert_eq!(icons.resolve("escaped", 20), None);
    }

    #[test]
    fn an_oversize_svg_is_refused() {
        let dir = crate::testing::test_dir("icons-oversize");
        let apps = dir.path().join("Big/scalable/apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(
            dir.path().join("Big/index.theme"),
            "[Icon Theme]\nDirectories=scalable/apps\n\
             [scalable/apps]\nSize=48\nType=Scalable\nMinSize=8\nMaxSize=512\n",
        )
        .unwrap();
        let small = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec();
        let mut big = small.clone();
        big.resize(MAX_SVG_BYTES as usize + 1, b' ');
        std::fs::write(apps.join("small.svg"), &small).unwrap();
        std::fs::write(apps.join("big.svg"), &big).unwrap();
        let mut icons = IconResolver::new("Big", vec![dir.path().to_path_buf()], Vec::new());
        assert_eq!(svg(icons.resolve("small", 20)), small);
        assert_eq!(icons.resolve("big", 20), None);
    }

    /// A symlink to an icon is read; one to a FIFO, a folder or nothing is
    /// not, and the FIFO doesn't hang the lookup.
    #[test]
    fn only_a_regular_file_is_read() {
        let dir = crate::testing::test_dir("icons-links");
        let pix = dir.path();
        std::os::unix::fs::symlink(
            fixtures().join("pixmaps/pixmap-only.png"),
            pix.join("linked.png"),
        )
        .unwrap();
        let fifo = pix.join("fifo.png");
        let c_path = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: mkfifo(3) on a NUL-terminated path in a test folder.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        std::fs::create_dir(pix.join("folder.png")).unwrap();
        std::os::unix::fs::symlink(pix.join("nowhere.png"), pix.join("dangling.png")).unwrap();
        let mut icons = IconResolver::new("none", Vec::new(), vec![pix.to_path_buf()]);
        assert_eq!(
            png(icons.resolve("linked", 20)),
            bytes("pixmaps/pixmap-only.png")
        );
        for name in ["fifo", "folder", "dangling"] {
            assert_eq!(icons.resolve(name, 20), None, "{name}");
        }
    }

    /// One file picked at two sizes is read once; a fresh resolver (the
    /// next scan) finds an icon installed since, and drops one removed.
    #[test]
    fn a_scan_shares_files_and_the_next_one_starts_over() {
        let dir = crate::testing::test_dir("icons-cache");
        let source = IconSource {
            theme: "none".into(),
            bases: Vec::new(),
            pixmaps: vec![dir.path().to_path_buf()],
        };
        assert_eq!(source.resolver().resolve("late", SIZE), None);
        std::fs::copy(
            fixtures().join("pixmaps/pixmap-only.png"),
            dir.path().join("late.png"),
        )
        .unwrap();
        let mut icons = source.resolver();
        let normal = icons.resolve("late", SIZE).expect("found by the next scan");
        let hidpi = icons.resolve("late", SIZE * 2).unwrap();
        assert!(Arc::ptr_eq(normal.bytes(), hidpi.bytes()), "one read");
        std::fs::remove_file(dir.path().join("late.png")).unwrap();
        assert_eq!(icons.resolve("late", SIZE), Some(normal), "same scan");
        assert_eq!(source.resolver().resolve("late", SIZE), None, "next scan");
    }

    /// The watch's icon folders: the bases and loose folders, every chain
    /// theme in every base (a missing one too), and the size folders
    /// looked in first.
    #[test]
    fn the_folders_cover_the_chain_and_the_sizes() {
        let icons = resolver("Active");
        let base = fixtures().join("icons");
        let folders = icons.folders(&[20, 40]);
        for expected in [
            base.clone(),
            fixtures().join("pixmaps"),
            base.join("Active"),
            base.join("Base"),
            base.join("hicolor"),
            base.join("Active/20x20/apps"),
            base.join("Active/20x20@2/apps"),
            // Base: 32 for 20 (closest above), 64 for 40.
            base.join("Base/32x32/apps"),
            base.join("Base/64x64/apps"),
            // hicolor: scalable matches both.
            base.join("hicolor/scalable/apps"),
        ] {
            assert!(folders.contains(&expected), "{expected:?} in {folders:?}");
        }
        assert!(!folders.contains(&base.join("Base/16x16/apps")));
        let missing = resolver("NotInstalled").folders(&[20]);
        assert!(
            missing.contains(&base.join("NotInstalled")),
            "followed down"
        );
    }

    /// The spec's folders, in priority order: `~/.icons`, each data
    /// folder's `icons/`, then the pixmaps folder.
    #[test]
    fn the_standard_source_lists_the_spec_s_folders_in_order() {
        let source = IconSource::standard(
            "Papirus",
            Some(Path::new("/home/u")),
            [Path::new("/home/u/.local/share"), Path::new("/usr/share")],
        );
        assert_eq!(source.theme, "Papirus");
        assert_eq!(
            source.bases,
            [
                PathBuf::from("/home/u/.icons"),
                PathBuf::from("/home/u/.local/share/icons"),
                PathBuf::from("/usr/share/icons"),
            ]
        );
        assert_eq!(source.pixmaps, [PathBuf::from(PIXMAPS)]);
        let homeless = IconSource::standard("Papirus", None, [Path::new("/usr/share")]);
        assert_eq!(homeless.bases, [PathBuf::from("/usr/share/icons")]);
    }

    /// An `index.theme` over [`MAX_INDEX_THEME_BYTES`] is not read: the
    /// theme doesn't count. At the cap, it does.
    #[test]
    fn an_oversize_index_theme_is_refused() {
        let dir = crate::testing::test_dir("icons-big-index");
        for (name, extra) in [("Fits", 0), ("Over", 1)] {
            let root = dir.path().join(name);
            std::fs::create_dir_all(root.join("20/apps")).unwrap();
            let mut text = String::from("[Icon Theme]\nDirectories=20/apps\n[20/apps]\nSize=20\n#");
            text.push_str(&"x".repeat(MAX_INDEX_THEME_BYTES as usize - text.len() - 1));
            text.push('\n');
            text.push_str(&"x".repeat(extra));
            assert_eq!(text.len() as u64, MAX_INDEX_THEME_BYTES + extra as u64);
            std::fs::write(root.join("index.theme"), text).unwrap();
            std::fs::copy(
                fixtures().join("pixmaps/pixmap-only.png"),
                root.join("20/apps/inside.png"),
            )
            .unwrap();
        }
        let base = vec![dir.path().to_path_buf()];
        let mut fits = IconResolver::new("Fits", base.clone(), Vec::new());
        assert!(fits.resolve("inside", 20).is_some(), "at the cap");
        let mut over = IconResolver::new("Over", base, Vec::new());
        assert!(over.themes.is_empty(), "one byte over: not read");
        assert_eq!(over.resolve("inside", 20), None);
    }
}
