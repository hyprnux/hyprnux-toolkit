//! Localization for the Hyprnux apps: i18next JSON v4 catalogs resolved
//! with ICU4X plural rules and number formats, the language and region
//! the user chose, and the checks a catalog set must pass.
//!
//! - [`locale`]: BCP-47 and POSIX tags, CLDR fallback chains (`fr-CA` →
//!   `fr` → `en`), the `LANGUAGE`/`LC_*` resolution order over an
//!   injected environment.
//! - [`keys`]: the shell config keys holding the choices.
//! - [`baseline`]: a `locale.conf` read as an environment.
//! - [`resolve`]: `--lang` > `i18n.language` > `i18n.accountLanguage` >
//!   the baseline, and the formatting region.
//! - [`io`]: the crate's only file reads (the two `locale.conf` files).
//! - [`catalog`]: catalog files merged into one table per locale.
//! - [`plural`]: CLDR plural categories.
//! - [`resolver`]: [`I18n`], a key to display text.
//! - [`check`]: the catalog rules (key parity, plural forms,
//!   placeholders, nesting, duplicates, a reserved namespace).
//! - [`log`]: the name the stderr messages start with.
//!
//! No UI and no process environment: every input (the `--lang` flag, the
//! config values, the files' paths and contents) comes from the app.

#![deny(rustdoc::broken_intra_doc_links)]

pub mod baseline;
pub mod catalog;
pub mod check;
pub mod io;
pub mod keys;
pub mod locale;
pub mod log;
pub mod plural;
pub mod resolve;
pub mod resolver;
#[cfg(feature = "test-data")]
pub mod test_data;

pub use catalog::Catalog;
pub use locale::Locale;
pub use resolver::{Args, I18n, Num};
