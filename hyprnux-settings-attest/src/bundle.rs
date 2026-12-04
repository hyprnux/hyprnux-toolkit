//! The `accept-page` bundle: the bytes of the
//! pages an administrator accepts for this computer, sent to the root
//! helper on its standard input, never as a path. The writer (Settings) and
//! the parser (the helper) live here, one next to the other, with a golden
//! file under `tests/vectors/actions/bundle/`, so they cannot drift apart.
//!
//! ```text
//! hyprnux-accept/1\n
//! page <pageId> <fileCount>\n
//! file <role> <relpath> <length>\n
//! <length bytes>
//! … (fileCount file blocks)
//! … (one page block per argv entry, in argv order)
//! end\n
//! ```
//!
//! `role` is `manifest` (exactly one per page), `catalog` or `bound`;
//! `relpath` is relative to the page's package folder. Caps are enforced
//! while reading, before any allocation: a manifest, a catalog and a bound
//! file have their own, the whole bundle 64 MiB, and a line 4 KiB. Anything
//! else is refused: a repeated path, a trailing byte after `end`.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{BufRead, BufReader, Read};

use crate::actions::argv::is_displayable;
use crate::ids::{is_bound_path, is_entry_page_id};
use crate::page::{is_catalog_name, CATALOG_CAP, PROGRAM_CAP};

/// The first line.
pub const MAGIC: &str = "hyprnux-accept/1";

/// The cap on the whole bundle: 64 MiB.
pub const MAX_TOTAL: u64 = 64 << 20;

/// The cap on one header line, in bytes.
pub const MAX_LINE: usize = 4096;

/// The most files of one page.
pub const MAX_FILES: usize = 512;

/// The most segments of a relpath.
pub const MAX_SEGMENTS: usize = 8;

/// The cap on a manifest: 256 KiB.
pub const MANIFEST_CAP: u64 = crate::json::MAX_BYTES as u64;

/// What a file of a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileRole {
    /// The page's manifest, at its `page_path`.
    Manifest,
    /// A catalog, in a `locales` folder.
    Catalog,
    /// A file the manifest binds (a script, a companion, a provider…).
    Bound,
}

impl FileRole {
    /// The word on the file's header line.
    pub fn word(self) -> &'static str {
        match self {
            FileRole::Manifest => "manifest",
            FileRole::Catalog => "catalog",
            FileRole::Bound => "bound",
        }
    }

    /// The role a word names.
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "manifest" => Some(FileRole::Manifest),
            "catalog" => Some(FileRole::Catalog),
            "bound" => Some(FileRole::Bound),
            _ => None,
        }
    }

    /// The largest file of this role.
    pub fn cap(self) -> u64 {
        match self {
            FileRole::Manifest => MANIFEST_CAP,
            FileRole::Catalog => CATALOG_CAP,
            FileRole::Bound => PROGRAM_CAP,
        }
    }
}

/// One file of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleFile {
    /// What it is.
    pub role: FileRole,
    /// Its path relative to the package folder ([`is_bundle_relpath`]).
    pub relpath: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// One page: its id and its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundlePage {
    /// The page id (a version 0 page's `id` too).
    pub page_id: String,
    /// The files: exactly one manifest, at most [`MAX_FILES`] in all.
    pub files: Vec<BundleFile>,
}

impl BundlePage {
    /// The manifest file.
    pub fn manifest(&self) -> Option<&BundleFile> {
        self.files
            .iter()
            .find(|file| file.role == FileRole::Manifest)
    }
}

/// What a bundle holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bundle {
    /// The pages, in the order of the command line's entries.
    pub pages: Vec<BundlePage>,
}

/// Why a bundle is refused (the helper's `refused stdin`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundleError {
    /// The reader failed (a deadline, a closed pipe…).
    Read(String),
    /// The input ended inside the bundle.
    Truncated,
    /// A line that is not what the format says there.
    Line(String),
    /// A page the command line does not name, or in another order.
    Page(String),
    /// Not a role.
    Role(String),
    /// A relpath the format refuses.
    Relpath(String),
    /// The same relpath twice in a page.
    Duplicate(String),
    /// A page without a manifest or with two, or with too many files.
    Files(String),
    /// A file over its role's cap.
    FileCap(String),
    /// More than [`MAX_TOTAL`] in all.
    TotalCap,
    /// Bytes after `end`.
    Trailing,
}

impl fmt::Display for BundleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BundleError::Read(why) => write!(f, "reading the bundle failed: {why}"),
            BundleError::Truncated => f.write_str("the bundle ends too soon"),
            BundleError::Line(line) => write!(f, "unexpected line {line:?}"),
            BundleError::Page(page) => write!(f, "unexpected page {page:?}"),
            BundleError::Role(role) => write!(f, "{role:?} is not a file role"),
            BundleError::Relpath(path) => write!(f, "{path:?} is not a path a bundle may carry"),
            BundleError::Duplicate(path) => write!(f, "{path:?} is in the bundle twice"),
            BundleError::Files(page) => write!(f, "page {page:?} has the wrong files"),
            BundleError::FileCap(path) => write!(f, "{path:?} is over its cap"),
            BundleError::TotalCap => write!(f, "more than {MAX_TOTAL} bytes in all"),
            BundleError::Trailing => f.write_str("bytes after the end"),
        }
    }
}

impl std::error::Error for BundleError {}

/// The names the verifier reads next to a page (its attestation
/// candidates and certificates): a copy must never carry one, or an
/// accepted page could bring its own.
fn is_verifier_name(segment: &str) -> bool {
    [".att", ".att.sig", ".delegation", ".delegation.sig"]
        .iter()
        .any(|suffix| segment.ends_with(suffix))
}

/// Whether `path` is a relpath a bundle may carry: a bound
/// path relative to the package folder (no leading `/`), at most
/// [`MAX_SEGMENTS`] segments, displayable, no segment starting with `.`,
/// none named like what the verifier reads ([`is_verifier_name`]), and
/// nothing but catalogs directly under a `locales` folder.
pub fn is_bundle_relpath(path: &str) -> bool {
    if path.starts_with('/') || !is_bound_path(path) || !is_displayable(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() > MAX_SEGMENTS
        || segments
            .iter()
            .any(|segment| segment.starts_with('.') || is_verifier_name(segment))
    {
        return false;
    }
    let (name, folders) = segments.split_last().expect("a bound path has a segment");
    match folders.iter().position(|folder| *folder == "locales") {
        // Anything under `locales` is a catalog, directly in it.
        Some(at) => at + 1 == folders.len() && is_catalog_name(name),
        None => true,
    }
}

fn check_file(file: &BundleFile) -> Result<(), BundleError> {
    if !is_bundle_relpath(&file.relpath) {
        return Err(BundleError::Relpath(file.relpath.clone()));
    }
    let in_locales = file
        .relpath
        .rsplit_once('/')
        .is_some_and(|(folder, _)| folder == "locales" || folder.ends_with("/locales"));
    // A catalog is a catalog name in a `locales` folder, and only that.
    if (file.role == FileRole::Catalog) != in_locales {
        return Err(BundleError::Relpath(file.relpath.clone()));
    }
    if file.bytes.len() as u64 > file.role.cap() {
        return Err(BundleError::FileCap(file.relpath.clone()));
    }
    Ok(())
}

fn check_page(page: &BundlePage) -> Result<(), BundleError> {
    if !is_entry_page_id(&page.page_id) {
        return Err(BundleError::Page(page.page_id.clone()));
    }
    let manifests = page
        .files
        .iter()
        .filter(|file| file.role == FileRole::Manifest)
        .count();
    if manifests != 1 || page.files.len() > MAX_FILES {
        return Err(BundleError::Files(page.page_id.clone()));
    }
    let mut seen = BTreeSet::new();
    for file in &page.files {
        check_file(file)?;
        if !seen.insert(file.relpath.as_str()) {
            return Err(BundleError::Duplicate(file.relpath.clone()));
        }
    }
    Ok(())
}

/// Writes a bundle, refusing what [`parse`] would refuse.
pub fn write(bundle: &Bundle) -> Result<Vec<u8>, BundleError> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC.as_bytes());
    out.push(b'\n');
    let mut seen_pages = BTreeSet::new();
    for page in &bundle.pages {
        check_page(page)?;
        if !seen_pages.insert(page.page_id.as_str()) {
            return Err(BundleError::Page(page.page_id.clone()));
        }
        out.extend_from_slice(format!("page {} {}\n", page.page_id, page.files.len()).as_bytes());
        for file in &page.files {
            out.extend_from_slice(
                format!(
                    "file {} {} {}\n",
                    file.role.word(),
                    file.relpath,
                    file.bytes.len()
                )
                .as_bytes(),
            );
            out.extend_from_slice(&file.bytes);
        }
        if out.len() as u64 > MAX_TOTAL {
            return Err(BundleError::TotalCap);
        }
    }
    out.extend_from_slice(b"end\n");
    Ok(out)
}

/// A header line, without its `\n`, at most [`MAX_LINE`] bytes.
fn read_line<R: Read>(reader: &mut BufReader<R>) -> Result<String, BundleError> {
    let mut line = Vec::new();
    let mut limited = reader.by_ref().take(MAX_LINE as u64 + 1);
    let read = limited
        .read_until(b'\n', &mut line)
        .map_err(|e| BundleError::Read(e.to_string()))?;
    if read == 0 {
        return Err(BundleError::Truncated);
    }
    if line.last() != Some(&b'\n') {
        // Over the cap, or the input ended in the middle of a line.
        return Err(if line.len() > MAX_LINE {
            BundleError::Line("(a line over the cap)".into())
        } else {
            BundleError::Truncated
        });
    }
    line.pop();
    String::from_utf8(line).map_err(|_| BundleError::Line("(not UTF-8)".into()))
}

/// A decimal number as `write` prints it: no sign, no leading zero.
fn read_length(text: &str, line: &str) -> Result<u64, BundleError> {
    let canonical = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    text.parse::<u64>()
        .ok()
        .filter(|_| canonical)
        .ok_or_else(|| BundleError::Line(line.to_string()))
}

/// Reads a bundle from `reader` (the helper's standard input, behind its
/// own deadline), which must hold exactly one page block per entry of
/// `expected` (the command line's page ids), in that order. Caps are
/// enforced as bytes arrive: a file's declared length is checked against
/// its role's cap and the total before any of it is read, and its bytes are
/// kept as they come, never allocated up front.
pub fn parse<R: Read>(reader: R, expected: &[String]) -> Result<Bundle, BundleError> {
    let mut reader = BufReader::new(reader);
    let magic = read_line(&mut reader)?;
    if magic != MAGIC {
        return Err(BundleError::Line(magic));
    }
    let mut total = 0u64;
    let mut pages = Vec::with_capacity(expected.len());
    for want in expected {
        let line = read_line(&mut reader)?;
        let words: Vec<&str> = line.split(' ').collect();
        let ["page", page_id, count] = words.as_slice() else {
            return Err(BundleError::Line(line));
        };
        if page_id != want {
            return Err(BundleError::Page((*page_id).to_string()));
        }
        let count = read_length(count, &line)?;
        if count == 0 || count > MAX_FILES as u64 {
            return Err(BundleError::Files((*page_id).to_string()));
        }
        let mut files = Vec::new();
        for _ in 0..count {
            let line = read_line(&mut reader)?;
            let words: Vec<&str> = line.split(' ').collect();
            let ["file", role, relpath, length] = words.as_slice() else {
                return Err(BundleError::Line(line));
            };
            let role =
                FileRole::from_word(role).ok_or_else(|| BundleError::Role((*role).to_string()))?;
            if !is_bundle_relpath(relpath) {
                return Err(BundleError::Relpath((*relpath).to_string()));
            }
            let length = read_length(length, &line)?;
            if length > role.cap() {
                return Err(BundleError::FileCap((*relpath).to_string()));
            }
            total = total.saturating_add(length);
            if total > MAX_TOTAL {
                return Err(BundleError::TotalCap);
            }
            let mut bytes = Vec::new();
            reader
                .by_ref()
                .take(length)
                .read_to_end(&mut bytes)
                .map_err(|e| BundleError::Read(e.to_string()))?;
            if bytes.len() as u64 != length {
                return Err(BundleError::Truncated);
            }
            files.push(BundleFile {
                role,
                relpath: (*relpath).to_string(),
                bytes,
            });
        }
        let page = BundlePage {
            page_id: (*page_id).to_string(),
            files,
        };
        check_page(&page)?;
        pages.push(page);
    }
    let end = read_line(&mut reader)?;
    if end != "end" {
        return Err(BundleError::Line(end));
    }
    let mut extra = [0u8; 1];
    match reader.read(&mut extra) {
        Ok(0) => Ok(Bundle { pages }),
        Ok(_) => Err(BundleError::Trailing),
        Err(e) => Err(BundleError::Read(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::ids::Digest;
    use crate::page::{compute, PageFiles, PageSource};

    const MANIFEST: &[u8] = include_bytes!("../tests/fixtures/netbox/action-root-script.json");
    const CATALOG: &[u8] = include_bytes!("../tests/fixtures/netbox/locales/en.json");
    const SCRIPT: &[u8] = include_bytes!("../tests/fixtures/netbox/settings-actions/set-hostname");
    const GOLDEN: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/actions/bundle/golden.bundle"
    );
    const GOLDEN_ARGS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/actions/bundle/golden.args"
    );

    fn file(role: FileRole, relpath: &str, bytes: &[u8]) -> BundleFile {
        BundleFile {
            role,
            relpath: relpath.to_string(),
            bytes: bytes.to_vec(),
        }
    }

    /// The fixture of the golden: Settings' netbox page (a root script, its
    /// catalog) and a second page with nothing bound.
    fn fixture() -> Bundle {
        let plain = br#"{"schemaVersion":1,"app":"com.example.netbox","id":"plain","configFile":"~/.config/hyprnux/netbox/plain.json","sections":[]}"#;
        Bundle {
            pages: vec![
                BundlePage {
                    page_id: "netbox".into(),
                    files: vec![
                        file(FileRole::Manifest, "action-root-script.json", MANIFEST),
                        file(FileRole::Catalog, "locales/en.json", CATALOG),
                        file(FileRole::Bound, "settings-actions/set-hostname", SCRIPT),
                    ],
                },
                BundlePage {
                    page_id: "plain".into(),
                    files: vec![file(FileRole::Manifest, "plain.json", plain)],
                },
            ],
        }
    }

    fn ids(bundle: &Bundle) -> Vec<String> {
        bundle
            .pages
            .iter()
            .map(|page| page.page_id.clone())
            .collect()
    }

    /// The `accept-page` arguments for the golden: what the app would
    /// build, each digest computed by the page body's own function. Both
    /// pages sit in one package folder, so each one's body holds that
    /// folder's catalogs, whichever page brought them into the bundle (the
    /// helper reads them from the folder).
    fn golden_args(bundle: &Bundle) -> String {
        let mut args = vec![
            "accept-page".to_string(),
            "v1".into(),
            "com.example.netbox".into(),
        ];
        let catalogs: Vec<&BundleFile> = bundle
            .pages
            .iter()
            .flat_map(|page| &page.files)
            .filter(|file| file.role == FileRole::Catalog)
            .collect();
        for page in &bundle.pages {
            let manifest = page.manifest().unwrap();
            let mut files = PageFiles::default();
            for file in &catalogs {
                files
                    .catalogs
                    .insert(file.relpath.clone(), file.bytes.clone());
            }
            for file in &page.files {
                if file.role == FileRole::Bound {
                    files.bound.insert(file.relpath.clone(), file.bytes.clone());
                }
            }
            let body = compute(
                &PageSource {
                    manifest: &manifest.bytes,
                    package_folder: "com.example.netbox",
                    page_path: &manifest.relpath,
                },
                &files,
            )
            .unwrap();
            args.push(format!(
                "{}:{}",
                page.page_id,
                body.digest().unwrap().short()
            ));
        }
        args.join(" ") + "\n"
    }

    #[test]
    fn the_golden_bundle_is_what_the_writer_writes_and_the_parser_reads() {
        let bundle = fixture();
        let written = write(&bundle).unwrap();
        let args = golden_args(&bundle);
        if std::env::var_os("HYPRNUX_BLESS_GOLDEN").is_some() {
            std::fs::create_dir_all(std::path::Path::new(GOLDEN).parent().unwrap()).unwrap();
            std::fs::write(GOLDEN, &written).unwrap();
            std::fs::write(GOLDEN_ARGS, &args).unwrap();
        }
        let golden = std::fs::read(GOLDEN).expect("the golden bundle");
        assert_eq!(
            written, golden,
            "the writer changed: bless the golden on purpose"
        );
        assert_eq!(
            std::fs::read_to_string(GOLDEN_ARGS).expect("the golden arguments"),
            args,
            "the page digests changed"
        );
        let parsed = parse(Cursor::new(&golden), &ids(&bundle)).unwrap();
        assert_eq!(parsed, bundle);
        // What the parser read goes back to the same bytes.
        assert_eq!(write(&parsed).unwrap(), golden);
        // The arguments of the golden are a command line the helper accepts.
        let words: Vec<String> = args.trim_end().split(' ').map(str::to_string).collect();
        assert!(crate::actions::argv::Call::parse(&words).is_ok());
        assert_eq!(Digest::of(&golden).as_str().len(), 64);
    }

    #[test]
    fn a_bundle_is_refused_when_it_is_not_exactly_the_format() {
        let good = write(&fixture()).unwrap();
        let expected = ids(&fixture());
        let refuse = |bytes: Vec<u8>, expected: &[String]| parse(Cursor::new(bytes), expected);
        // Wrong page set, order or count.
        assert!(refuse(good.clone(), &["plain".into(), "netbox".into()]).is_err());
        assert!(refuse(good.clone(), &["netbox".into()]).is_err());
        assert!(refuse(good.clone(), &["netbox".into(), "plain".into(), "x".into()]).is_err());
        // Truncated anywhere, byte by byte of the tail.
        for cut in (0..good.len()).step_by(7) {
            assert!(
                refuse(good[..cut].to_vec(), &expected).is_err(),
                "cut at {cut}"
            );
        }
        // A trailing byte, and a trailing line.
        let mut more = good.clone();
        more.push(b'\n');
        assert_eq!(refuse(more, &expected), Err(BundleError::Trailing));
        let mut more = good.clone();
        more.extend_from_slice(b"end\n");
        assert_eq!(refuse(more, &expected), Err(BundleError::Trailing));
        // A changed magic, a missing end.
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let other = text(&good).replacen("hyprnux-accept/1", "hyprnux-accept/2", 1);
        assert!(refuse(other.into_bytes(), &expected).is_err());
        let no_end = good[..good.len() - 4].to_vec();
        assert!(refuse(no_end, &expected).is_err());
        // A file length that lies (too short: the next header is garbage).
        let lying = text(&good).replacen("locales/en.json ", "locales/en.json 1", 1);
        assert!(refuse(lying.into_bytes(), &expected).is_err());
        // Non-canonical numbers.
        for number in ["01", "+3", "-1", "0x3", " 3", ""] {
            let line = format!(
                "hyprnux-accept/1\npage plain 1\nfile manifest plain.json {number}\n{{}}end\n"
            );
            assert!(
                refuse(line.into_bytes(), &["plain".into()]).is_err(),
                "{number:?}"
            );
        }
    }

    #[test]
    fn caps_are_enforced_before_the_bytes_arrive() {
        let header = |role: &str, relpath: &str, length: u64| {
            format!("hyprnux-accept/1\npage p 1\nfile {role} {relpath} {length}\n").into_bytes()
        };
        let p = ["p".to_string()];
        // Over the role's cap: refused at the header, though no byte follows
        // (a reader that would block never gets asked).
        for (role, relpath, length) in [
            ("manifest", "p.json", MANIFEST_CAP + 1),
            ("catalog", "locales/en.json", CATALOG_CAP + 1),
            ("bound", "run.sh", PROGRAM_CAP + 1),
            ("bound", "run.sh", u64::MAX),
        ] {
            struct Hang(Cursor<Vec<u8>>);
            impl Read for Hang {
                fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                    match self.0.read(buf)? {
                        0 => panic!("the parser asked for the bytes of an over-cap file"),
                        n => Ok(n),
                    }
                }
            }
            let error = parse(Hang(Cursor::new(header(role, relpath, length))), &p).unwrap_err();
            assert!(
                matches!(error, BundleError::FileCap(_)),
                "{role} {length}: {error:?}"
            );
        }
        // Files each under their cap but over 64 MiB in all: refused at
        // the header that crosses the total.
        let reader = Cursor::new(format!(
            "hyprnux-accept/1\npage p 2\nfile bound a {PROGRAM_CAP}\n"
        ))
        .chain(std::io::repeat(b'x').take(PROGRAM_CAP))
        .chain(Cursor::new("file bound b 1\n"));
        assert_eq!(parse(reader, &p), Err(BundleError::TotalCap));
    }

    #[test]
    fn a_line_is_capped() {
        let mut long = b"hyprnux-accept/1\npage p 1\nfile bound ".to_vec();
        long.extend(std::iter::repeat_n(b'a', MAX_LINE + 10));
        assert!(parse(Cursor::new(long), &["p".to_string()]).is_err());
    }

    #[test]
    fn relpaths() {
        for ok in [
            "a.json",
            "page.json",
            "settings-actions/set-hostname",
            "a/b/c/d/e/f/g/h",
            "locales/en.json",
            "net/locales/fr.json",
            "x.att.txt",
            "attack",
        ] {
            assert!(is_bundle_relpath(ok), "{ok}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "./a",
            "a//b",
            "a/",
            ".hidden",
            "a/.hidden",
            "a/b/c/d/e/f/g/h/i",
            "x.att",
            "x.att.sig",
            "x.delegation",
            "x.delegation.sig",
            "sub/page.json.att",
            "locales/notjson.txt",
            "locales/sub/en.json",
            "locales/.json",
            "a\nb",
            "a\u{202e}b",
            "a\u{200b}b",
            "a b",
            "a|b",
        ] {
            assert!(!is_bundle_relpath(bad), "{bad:?}");
        }
    }

    #[test]
    fn roles_and_pages_are_checked_alike_by_writer_and_parser() {
        let manifest = file(FileRole::Manifest, "p.json", b"{}");
        let page = |files: Vec<BundleFile>| Bundle {
            pages: vec![BundlePage {
                page_id: "p".into(),
                files,
            }],
        };
        assert!(write(&page(vec![manifest.clone()])).is_ok());
        let refused = [
            // No manifest, two manifests.
            page(vec![file(FileRole::Bound, "run.sh", b"")]),
            page(vec![
                manifest.clone(),
                file(FileRole::Manifest, "q.json", b"{}"),
            ]),
            page(Vec::new()),
            // A repeated path.
            page(vec![manifest.clone(), file(FileRole::Bound, "p.json", b"")]),
            // A catalog outside locales, a bound file inside it.
            page(vec![
                manifest.clone(),
                file(FileRole::Catalog, "en.json", b"{}"),
            ]),
            page(vec![
                manifest.clone(),
                file(FileRole::Bound, "locales/en.json", b"{}"),
            ]),
            // Verifier names, dot names, absolute paths.
            page(vec![
                manifest.clone(),
                file(FileRole::Bound, "p.json.att", b""),
            ]),
            page(vec![manifest.clone(), file(FileRole::Bound, ".x", b"")]),
            page(vec![
                manifest.clone(),
                file(FileRole::Bound, "/usr/bin/x", b""),
            ]),
            // A manifest over its cap.
            page(vec![file(
                FileRole::Manifest,
                "p.json",
                &vec![b' '; MANIFEST_CAP as usize + 1],
            )]),
        ];
        for bundle in refused {
            assert!(write(&bundle).is_err(), "{bundle:?}");
        }
        // Two pages of one id, a bad page id, a built-in one.
        let twice = Bundle {
            pages: vec![
                BundlePage {
                    page_id: "p".into(),
                    files: vec![manifest.clone()],
                },
                BundlePage {
                    page_id: "p".into(),
                    files: vec![manifest.clone()],
                },
            ],
        };
        assert!(write(&twice).is_err());
        for id in ["", "a b", "builtin-avahi", "a:b", "a/b"] {
            let bundle = Bundle {
                pages: vec![BundlePage {
                    page_id: id.into(),
                    files: vec![manifest.clone()],
                }],
            };
            assert!(write(&bundle).is_err(), "{id:?}");
        }
        // The parser refuses the same shapes written by hand.
        let hand =
            "hyprnux-accept/1\npage p 2\nfile manifest p.json 2\n{}file bound p.json 0\nend\n";
        assert!(parse(Cursor::new(hand.as_bytes().to_vec()), &["p".to_string()]).is_err());
        let hand = "hyprnux-accept/1\npage p 1\nfile manifest p.json.att 2\n{}end\n";
        assert!(parse(Cursor::new(hand.as_bytes().to_vec()), &["p".to_string()]).is_err());
        let hand = "hyprnux-accept/1\npage p 1\nfile config p.json 2\n{}end\n";
        assert!(matches!(
            parse(Cursor::new(hand.as_bytes().to_vec()), &["p".to_string()]),
            Err(BundleError::Role(_))
        ));
    }
}
