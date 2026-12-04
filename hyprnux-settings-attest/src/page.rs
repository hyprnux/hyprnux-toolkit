//! The page body and its digest: the fingerprint of a
//! page, recomputed by every verifier from the manifest bytes and the bytes
//! of every file it binds, which the caller reads and hands over (this crate
//! reads nothing). [`requests`] says which files those are.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canonical::{to_canonical, CanonicalError};
use crate::capabilities::{extract, Capabilities, Class, Flag, Item, Right};
use crate::documents::tag;
use crate::ids::{is_bound_path, is_builtin_page_id, AppId, Digest, PageId};

tag!(
    /// The `type` of a page body: `org.hyprnux.settings.page/1`.
    PageTag,
    "org.hyprnux.settings.page/1"
);

/// Where shortcut catalogs live; a `shortcuts` body's `pagePath` is
/// relative to it.
pub const SHORTCUTS_DIR: &str = "/usr/share/hyprnux/shortcuts.d";

/// The largest script file: 1 MiB.
pub const SCRIPT_CAP: u64 = 1 << 20;
/// The largest companion or provider program: 64 MiB.
pub const PROGRAM_CAP: u64 = 64 << 20;
/// The largest catalog: 1 MiB.
pub const CATALOG_CAP: u64 = 1 << 20;
/// The largest shortcut catalog: 1 MiB.
pub const SHORTCUTS_CAP: u64 = 1 << 20;

/// What a page body describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A manifest without `extends`.
    Page,
    /// A manifest with `extends`.
    Extension,
    /// The standalone attestation of a shortcut catalog.
    Shortcuts,
}

/// The page body: never shipped, never trusted, recomputed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PageBody {
    /// `org.hyprnux.settings.page/1`.
    #[serde(rename = "type")]
    pub doc_type: PageTag,
    /// The manifest's `app`; for version 0, `folder:<package folder>`.
    pub app: String,
    /// The manifest's `id`.
    pub page_id: String,
    /// Page, extension or shortcut catalog.
    pub kind: Kind,
    /// The manifest's path relative to the package folder.
    pub page_path: String,
    /// 0 or 1.
    pub schema_version: u64,
    /// The hash of the manifest bytes.
    pub manifest_sha256: Digest,
    /// Every catalog of the page (path relative to the package folder).
    pub catalogs: BTreeMap<String, Digest>,
    /// Every `script` executor's `run.path`.
    pub scripts: BTreeMap<String, Digest>,
    /// The union of every script's `companions`.
    pub companions: BTreeMap<String, Digest>,
    /// Every `providers[].exec`.
    pub providers: BTreeMap<String, Digest>,
    /// Every `shortcutCatalogs` entry.
    pub shortcut_catalogs: BTreeMap<String, Digest>,
    /// `extract(M)`.
    pub capabilities: Capabilities,
}

/// The largest page body a reader accepts: 1 MiB.
pub const PAGE_BODY_CAP: usize = 1 << 20;

impl PageBody {
    /// Reads a page body printed by the attestation tool or
    /// `--check-manifests` (never trusted: a verifier recomputes it):
    /// canonical bytes, exact `type`, strict schema.
    pub fn parse(bytes: &[u8]) -> Result<Self, crate::documents::DocumentError> {
        crate::documents::parse_typed(bytes, PageTag::VALUE, PAGE_BODY_CAP)
    }

    /// Its canonical bytes.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, CanonicalError> {
        let value =
            serde_json::to_value(self).map_err(|e| CanonicalError::Syntax(e.to_string()))?;
        to_canonical(&value)
    }

    /// `pageDigest`: the SHA-256 of its canonical bytes.
    pub fn digest(&self) -> Result<Digest, CanonicalError> {
        self.canonical_bytes().map(|bytes| Digest::of(&bytes))
    }

    /// The same body for `app`: a `shortcuts` body takes the app of the
    /// attestation it is compared with.
    pub fn with_app(&self, app: &str) -> PageBody {
        PageBody {
            app: app.to_owned(),
            ..self.clone()
        }
    }
}

/// Why a page body could not be computed. The verifier reads each as the
/// reason [`BodyError::reason`] names.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BodyError {
    /// The manifest is not JSON, or a field the body needs is missing or
    /// not of its grammar (a load error).
    #[error("the manifest is malformed: {0}")]
    Malformed(String),
    /// A bound path is outside the grammar of a bound path (a load error).
    #[error("{0:?} is not a valid bound path")]
    BadPath(String),
    /// A file the body needs was not handed over (it could not be read).
    #[error("{0} could not be read")]
    Missing(String),
    /// A file is over its size cap, so it is unreadable.
    #[error("{path} is larger than {cap} bytes")]
    TooLarge {
        /// The file.
        path: String,
        /// Its cap.
        cap: u64,
    },
    /// A catalog handed over is not one of the page's catalog folders.
    #[error("{0} is not a catalog of this page")]
    UnexpectedCatalog(String),
    /// A file's hash differs from the one the manifest declares.
    #[error("{path} has hash {found}, the manifest declares {declared}")]
    HashMismatch {
        /// The file.
        path: String,
        /// The hash the manifest declares.
        declared: String,
        /// The hash of the bytes handed over.
        found: Digest,
    },
}

/// What a bound file is, with its size cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// A `script` executor's `run.path`.
    Script,
    /// A script's companion program.
    Companion,
    /// An external provider's `exec`.
    Provider,
    /// A `shortcutCatalogs` entry.
    ShortcutCatalog,
}

impl Role {
    /// The largest file of this role.
    pub fn cap(self) -> u64 {
        match self {
            Role::Script => SCRIPT_CAP,
            Role::Companion | Role::Provider => PROGRAM_CAP,
            Role::ShortcutCatalog => SHORTCUTS_CAP,
        }
    }
}

/// One file the manifest binds: its path as written (relative to the
/// package folder, or absolute), its role, and the hash it declares.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BoundFile {
    /// The path as the manifest writes it.
    pub path: String,
    /// What it is.
    pub role: Role,
    /// The SHA-256 the manifest declares (none for a shortcut catalog).
    pub declared: Option<String>,
}

/// The files a caller reads to compute a page body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileRequests {
    /// The folders, relative to the package folder, whose `*.json` regular
    /// files ([`is_catalog_name`]) are the page's catalogs: `X/locales` for
    /// every folder `X` from the manifest's own folder up to the package
    /// folder.
    pub catalog_folders: Vec<String>,
    /// Every bound file, sorted, without duplicates.
    pub files: Vec<BoundFile>,
}

/// The bytes a caller read for a page body, by path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageFiles {
    /// Every catalog found in [`FileRequests::catalog_folders`], by its path
    /// relative to the package folder (`network/locales/en.json`).
    pub catalogs: BTreeMap<String, Vec<u8>>,
    /// Every [`BoundFile`], by its path as written. A file that could not
    /// be read is left out.
    pub bound: BTreeMap<String, Vec<u8>>,
}

/// The manifest and where it lies.
#[derive(Debug, Clone, Copy)]
pub struct PageSource<'a> {
    /// The manifest bytes, read once.
    pub manifest: &'a [u8],
    /// The package folder's name (`hyprnux-shell`).
    pub package_folder: &'a str,
    /// The manifest's path relative to the package folder (`bar.json`,
    /// `network/wifi.json`).
    pub page_path: &'a str,
}

/// Whether a file named `name` in a `locales` folder is a catalog: a
/// `*.json` name of the path grammar (no leading dot).
pub fn is_catalog_name(name: &str) -> bool {
    name.len() > ".json".len()
        && name.ends_with(".json")
        && !name.contains('/')
        && is_bound_path(name)
}

/// The catalog folders of a manifest at `page_path`.
pub fn catalog_folders(page_path: &str) -> Vec<String> {
    let mut parts: Vec<&str> = page_path.split('/').collect();
    parts.pop();
    let mut folders = Vec::new();
    loop {
        let mut folder = parts.join("/");
        if !folder.is_empty() {
            folder.push('/');
        }
        folder.push_str("locales");
        folders.push(folder);
        if parts.pop().is_none() {
            return folders;
        }
    }
}

/// A manifest, read the bounded way: at most 256 KiB, nested at
/// most 32 levels, no repeated key.
fn parse_manifest(bytes: &[u8]) -> Result<Value, BodyError> {
    crate::json::parse_bounded(bytes, crate::json::MAX_BYTES, crate::json::MAX_DEPTH)
        .map_err(|e| BodyError::Malformed(e.to_string()))
}

fn schema_version(manifest: &Value) -> Result<u64, BodyError> {
    match manifest.get("schemaVersion") {
        None => Ok(0),
        Some(version) => version
            .as_u64()
            .ok_or_else(|| BodyError::Malformed("schemaVersion is not a whole number".into())),
    }
}

fn check_page_path(page_path: &str) -> Result<(), BodyError> {
    if page_path.starts_with('/') || !is_bound_path(page_path) {
        return Err(BodyError::BadPath(page_path.to_owned()));
    }
    Ok(())
}

/// The files a caller must read to compute the body of `manifest` at
/// `page_path`. A version 0 manifest binds no file (only its
/// catalogs count).
pub fn requests(manifest: &Value, page_path: &str) -> Result<FileRequests, BodyError> {
    check_page_path(page_path)?;
    let mut files = Vec::new();
    if schema_version(manifest)? >= 1 {
        let bound = |path: &str, role, declared: Option<&Value>| {
            if !is_bound_path(path) {
                return Err(BodyError::BadPath(path.to_owned()));
            }
            Ok(BoundFile {
                path: path.to_owned(),
                role,
                declared: declared.map(|it| it.as_str().unwrap_or_default().to_owned()),
            })
        };
        let declared_or_empty =
            |value: &Value| Some(value.get("sha256").cloned().unwrap_or_default());
        for action in manifest
            .get("actions")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|actions| actions.values())
        {
            let Some(run) = action
                .get("run")
                .filter(|run| run.get("kind").and_then(Value::as_str) == Some("script"))
            else {
                continue;
            };
            if let Some(path) = run.get("path").and_then(Value::as_str) {
                files.push(bound(path, Role::Script, declared_or_empty(run).as_ref())?);
            }
            for (path, digest) in run
                .get("companions")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                files.push(bound(path, Role::Companion, Some(digest))?);
            }
        }
        for provider in manifest
            .get("providers")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|providers| providers.values())
        {
            if let Some(path) = provider.get("exec").and_then(Value::as_str) {
                files.push(bound(
                    path,
                    Role::Provider,
                    declared_or_empty(provider).as_ref(),
                )?);
            }
        }
        for path in manifest
            .get("shortcutCatalogs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            files.push(bound(path, Role::ShortcutCatalog, None)?);
        }
    }
    files.sort();
    files.dedup();
    Ok(FileRequests {
        catalog_folders: catalog_folders(page_path),
        files,
    })
}

fn digest_capped(path: &str, bytes: &[u8], cap: u64) -> Result<Digest, BodyError> {
    if bytes.len() as u64 > cap {
        return Err(BodyError::TooLarge {
            path: path.to_owned(),
            cap,
        });
    }
    Ok(Digest::of(bytes))
}

/// Computes the page body of `source` from the bytes in `files`: every
/// requested file must be there, under its cap, with the hash the manifest
/// declares; every catalog must lie in a catalog folder.
pub fn compute(source: &PageSource<'_>, files: &PageFiles) -> Result<PageBody, BodyError> {
    let manifest = parse_manifest(source.manifest)?;
    let version = schema_version(&manifest)?;
    let wanted = requests(&manifest, source.page_path)?;
    if source.package_folder.contains('/') || !is_bound_path(source.package_folder) {
        return Err(BodyError::BadPath(source.package_folder.to_owned()));
    }
    let id = manifest
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| BodyError::Malformed("id is missing".into()))?;
    // `builtin-` ids name actions compiled into the root helper:
    // no manifest of any version may carry one.
    if is_builtin_page_id(id) {
        return Err(BodyError::Malformed(format!(
            "the page id {id:?} is reserved for Settings' built-in actions"
        )));
    }
    let app = if version >= 1 {
        let app = manifest
            .get("app")
            .and_then(Value::as_str)
            .ok_or_else(|| BodyError::Malformed("app is missing".into()))?;
        AppId::parse(app).map_err(|e| BodyError::Malformed(e.to_string()))?;
        PageId::parse(id).map_err(|e| BodyError::Malformed(e.to_string()))?;
        app.to_owned()
    } else {
        format!("folder:{}", source.package_folder)
    };

    let mut catalogs = BTreeMap::new();
    for (path, bytes) in &files.catalogs {
        let expected = path.rsplit_once('/').is_some_and(|(folder, name)| {
            wanted.catalog_folders.iter().any(|it| it == folder) && is_catalog_name(name)
        });
        if !expected {
            return Err(BodyError::UnexpectedCatalog(path.clone()));
        }
        catalogs.insert(path.clone(), digest_capped(path, bytes, CATALOG_CAP)?);
    }

    let mut maps: BTreeMap<Role, BTreeMap<String, Digest>> = BTreeMap::new();
    for file in &wanted.files {
        let bytes = files
            .bound
            .get(&file.path)
            .ok_or_else(|| BodyError::Missing(file.path.clone()))?;
        let found = digest_capped(&file.path, bytes, file.role.cap())?;
        if let Some(declared) = &file.declared {
            if declared != found.as_str() {
                return Err(BodyError::HashMismatch {
                    path: file.path.clone(),
                    declared: declared.clone(),
                    found,
                });
            }
        }
        maps.entry(file.role)
            .or_default()
            .insert(file.path.clone(), found);
    }
    let mut take = |role| maps.remove(&role).unwrap_or_default();

    Ok(PageBody {
        doc_type: PageTag,
        app,
        page_id: id.to_owned(),
        kind: if manifest.get("extends").is_some() {
            Kind::Extension
        } else {
            Kind::Page
        },
        page_path: source.page_path.to_owned(),
        schema_version: version,
        manifest_sha256: Digest::of(source.manifest),
        catalogs,
        scripts: take(Role::Script),
        companions: take(Role::Companion),
        providers: take(Role::Provider),
        shortcut_catalogs: take(Role::ShortcutCatalog),
        capabilities: extract(&manifest),
    })
}

/// The body of a shortcut catalog shipped without a page (kind
/// `shortcuts`): `catalog_path` is relative to [`SHORTCUTS_DIR`], `app` the
/// attestation's own claim.
pub fn shortcuts_body(
    app: &AppId,
    catalog_path: &str,
    bytes: &[u8],
) -> Result<PageBody, BodyError> {
    check_page_path(catalog_path)?;
    let name = catalog_path.rsplit('/').next().unwrap_or(catalog_path);
    let page_id = name
        .strip_suffix(".json")
        .filter(|id| PageId::parse(id).is_ok())
        .ok_or_else(|| BodyError::BadPath(catalog_path.to_owned()))?;
    let absolute = format!("{SHORTCUTS_DIR}/{catalog_path}");
    let manifest_sha256 = digest_capped(&absolute, bytes, SHORTCUTS_CAP)?;
    Ok(PageBody {
        doc_type: PageTag,
        app: app.to_string(),
        page_id: page_id.to_owned(),
        kind: Kind::Shortcuts,
        page_path: catalog_path.to_owned(),
        schema_version: 1,
        manifest_sha256,
        catalogs: BTreeMap::new(),
        scripts: BTreeMap::new(),
        companions: BTreeMap::new(),
        providers: BTreeMap::new(),
        shortcut_catalogs: BTreeMap::new(),
        capabilities: Capabilities {
            class: Class::User,
            items: vec![Item {
                class: Class::User,
                flags: Vec::<Flag>::new(),
                reference: format!("shortcuts:{absolute}"),
                right: Right::Exec,
            }],
            requires: Vec::new(),
            writes: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_folders_go_up_to_the_package_folder() {
        assert_eq!(catalog_folders("bar.json"), ["locales"]);
        assert_eq!(
            catalog_folders("network/wifi/wifi.json"),
            ["network/wifi/locales", "network/locales", "locales"]
        );
    }

    #[test]
    fn catalog_names() {
        assert!(is_catalog_name("en.json"));
        assert!(is_catalog_name("pt-BR.json"));
        for bad in [".json", ".en.json", "en.json5", "a b.json", "x/en.json"] {
            assert!(!is_catalog_name(bad), "{bad}");
        }
    }

    fn v1_manifest(run: &str) -> Vec<u8> {
        format!(
            r#"{{"schemaVersion":1,"app":"com.example.a","id":"a","configFile":"~/.config/hyprnux/a/a.json",
            "actions":{{"go":{{"label":"Go","run":{run}}}}},"sections":[]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn a_v1_body_binds_its_script_with_its_hash() {
        let script = b"#!/bin/sh\necho hi\n";
        let digest = Digest::of(script);
        let manifest = v1_manifest(&format!(
            r#"{{"kind":"script","path":"bin/go","sha256":"{digest}","companions":{{"/usr/lib/a/helper":"{}"}}}}"#,
            Digest::of(b"helper")
        ));
        let source = PageSource {
            manifest: &manifest,
            package_folder: "a",
            page_path: "sub/a.json",
        };
        let mut files = PageFiles::default();
        files.bound.insert("bin/go".into(), script.to_vec());
        files
            .bound
            .insert("/usr/lib/a/helper".into(), b"helper".to_vec());
        files
            .catalogs
            .insert("locales/en.json".into(), b"{}".to_vec());
        files
            .catalogs
            .insert("sub/locales/fr.json".into(), b"{}".to_vec());
        let body = compute(&source, &files).unwrap();
        assert_eq!(body.app, "com.example.a");
        assert_eq!(body.kind, Kind::Page);
        assert_eq!(body.scripts["bin/go"], digest);
        assert_eq!(body.companions.len(), 1);
        assert_eq!(body.catalogs.len(), 2);
        assert_eq!(body.manifest_sha256, Digest::of(&manifest));

        let mut tampered = files.clone();
        tampered.bound.insert("bin/go".into(), b"rm -rf\n".to_vec());
        assert!(matches!(
            compute(&source, &tampered),
            Err(BodyError::HashMismatch { .. })
        ));
        let mut missing = files.clone();
        missing.bound.remove("/usr/lib/a/helper");
        assert_eq!(
            compute(&source, &missing),
            Err(BodyError::Missing("/usr/lib/a/helper".into()))
        );
        let mut stray = files.clone();
        stray
            .catalogs
            .insert("other/locales/en.json".into(), b"{}".to_vec());
        assert!(matches!(
            compute(&source, &stray),
            Err(BodyError::UnexpectedCatalog(_))
        ));
    }

    #[test]
    fn a_bound_path_out_of_the_grammar_is_refused() {
        for path in ["../x", "a/./b", "~/x", "a b", ".hidden"] {
            let manifest = v1_manifest(&format!(
                r#"{{"kind":"script","path":"{path}","sha256":"0"}}"#
            ));
            let source = PageSource {
                manifest: &manifest,
                package_folder: "a",
                page_path: "a.json",
            };
            assert_eq!(
                compute(&source, &PageFiles::default()),
                Err(BodyError::BadPath(path.into())),
                "{path}"
            );
        }
    }

    #[test]
    fn a_v0_body_is_grouped_by_its_folder() {
        let manifest = br#"{"id":"bar","sections":[]}"#;
        let body = compute(
            &PageSource {
                manifest,
                package_folder: "hyprnux-shell",
                page_path: "bar.json",
            },
            &PageFiles::default(),
        )
        .unwrap();
        assert_eq!(body.app, "folder:hyprnux-shell");
        assert_eq!(body.schema_version, 0);
        let digest = body.digest().unwrap();
        assert_eq!(digest, Digest::of(&body.canonical_bytes().unwrap()));
        assert_ne!(body.with_app("x").digest().unwrap(), digest);
    }

    #[test]
    fn a_manifest_is_read_the_bounded_way() {
        let compute_of = |manifest: &[u8]| {
            compute(
                &PageSource {
                    manifest,
                    package_folder: "a",
                    page_path: "a.json",
                },
                &PageFiles::default(),
            )
        };
        // A repeated key (what serde_json would silently resolve), at any depth.
        for manifest in [
            br#"{"id":"a","id":"b","sections":[]}"#.as_slice(),
            br#"{"id":"a","sections":[{"title":"x","title":"y"}]}"#,
            br#"{"id":"a","sections":[],"s\u0065ctions":[]}"#,
        ] {
            let error = compute_of(manifest).unwrap_err();
            assert!(
                matches!(&error, BodyError::Malformed(why) if why.contains("repeated")),
                "{error:?}"
            );
        }
        // Deeper than the bound, and bigger than the cap.
        let deep = format!(r#"{{"id":"a","x":{}{}}}"#, "[".repeat(40), "]".repeat(40));
        assert!(matches!(
            compute_of(deep.as_bytes()),
            Err(BodyError::Malformed(_))
        ));
        let big = format!(
            r#"{{"id":"a","x":"{}"}}"#,
            "y".repeat(crate::json::MAX_BYTES)
        );
        assert!(matches!(
            compute_of(big.as_bytes()),
            Err(BodyError::Malformed(_))
        ));
    }

    #[test]
    fn a_built_in_page_id_is_refused_in_any_manifest() {
        for manifest in [
            br#"{"id":"builtin-avahi","sections":[]}"#.as_slice(),
            br#"{"schemaVersion":1,"app":"com.example.a","id":"builtin-x","configFile":"~/.config/hyprnux/a/a.json","sections":[]}"#,
        ] {
            let error = compute(
                &PageSource {
                    manifest,
                    package_folder: "a",
                    page_path: "a.json",
                },
                &PageFiles::default(),
            )
            .unwrap_err();
            assert!(
                matches!(&error, BodyError::Malformed(why) if why.contains("reserved")),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_shortcuts_body() {
        let app = AppId::parse("org.hyprnux.configs").unwrap();
        let body = shortcuts_body(&app, "hyprnux-configs.json", b"{}").unwrap();
        assert_eq!(body.page_id, "hyprnux-configs");
        assert_eq!(body.kind, Kind::Shortcuts);
        assert_eq!(
            body.capabilities.items[0].reference,
            "shortcuts:/usr/share/hyprnux/shortcuts.d/hyprnux-configs.json"
        );
        assert!(shortcuts_body(&app, "/abs.json", b"{}").is_err());
        assert!(shortcuts_body(&app, "x.toml", b"{}").is_err());
    }
}
