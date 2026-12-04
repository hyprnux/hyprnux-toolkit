---
title: "hyprnux-i18n"
audience: contributor
---

# hyprnux-i18n

How a Hyprnux app picks its language and shows its strings. It covers:

- the language and region the user chose;
- i18next JSON v4 catalogs;
- ICU4X plurals and number formats;
- the rules a catalog set must pass.

The crate reads two files and nothing else, both at paths the app gives: the account's `locale.conf` and the system's. It never reads the process environment. Catalog discovery stays in the app, which hands each file's text to `Catalog::add_json`.

```rust,no_run
use std::path::Path;
use std::sync::Arc;
use hyprnux_i18n::resolve::{self, LanguageInputs};
use hyprnux_i18n::{io, Args, Catalog, I18n};

let baseline = io::read_baseline(
    Some(Path::new("/home/ada/.config/locale.conf")),
    Path::new("/etc/locale.conf"),
);
let (locale, chain) = resolve::language(&LanguageInputs {
    language_override: None, // --lang
    language: "auto",        // i18n.language
    account_language: "auto", // i18n.accountLanguage
    baseline: &baseline,
});
let region = resolve::region("auto", &baseline, &locale); // i18n.region

let mut catalog = Catalog::default();
catalog.add_json("en.json".into(), "en", r#"{"app": {"items_one": "{{count}} item", "items_other": "{{count}} items"}}"#, true);
let i18n = I18n::with_region(Arc::new(catalog), locale, chain, region);
println!("{}", i18n.t("app.items", &Args::new().count(3)));
```

To check a catalog set, call `check::check_catalog` with the app's own rules: the keys it looks up with a count, its reserved namespace, and how a path reads in a message. The app formats the report.

The `datetime` feature adds date and time arguments.

`tests/vectors/resolution.json` holds the answers every implementation of these rules must give.
