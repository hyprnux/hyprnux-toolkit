---
title: "hyprnux-policy"
audience: contributor
---

# hyprnux-policy

Reads an administrator locks file: a JSON object that pins config keys to a
value, nested like the config file, keys full from its root.

```json
{ "sources": { "aur": { "enabled": false } } }
```

An unprivileged app (to grey out locked controls) and a root helper (to
enforce the locks) call the same function and reach the same verdict on any
input.

The example does not run in the doc tests (`no_run`): its paths are real
system paths, which may exist on the machine running them.

```rust,no_run
use std::path::Path;
use hyprnux_policy::{read_locks, validate_path, LeafType, Schema, Trust};
# fn main() -> Result<(), Box<dyn std::error::Error>> {

let schema = Schema::new([
    ("sources.aur.enabled", LeafType::Bool),
    ("sources.allowed_repos", LeafType::StringArray),
])?;
let candidates = ["/etc/hyprnux/store-locks.json", "/usr/lib/hyprnux/store-locks.json"];
match read_locks(&candidates, &schema, &Trust::system()) {
    Ok(Some(locks)) => { /* locks.source, locks.values["sources.aur.enabled"] */ }
    Ok(None) => { /* no file: nothing is locked */ }
    Err(e) => eprintln!("{e}"), // refuse; e.code() names the reason
}
validate_path(Path::new("/etc/hyprnux/store-locks.json"), &Trust::system())?;
# Ok(())
# }
```

## Rules

- The candidates are tried in order; the first file that exists wins whole
  (no key-by-key merge). No file at all gives `Ok(None)`.
- Only "does not exist" (`ENOENT`, at any component) moves on to the next
  candidate. Anything else is an error and never falls through.
- Every candidate is validated first: absolute, normalized (no empty, `.` or
  `..` part, no trailing slash) and a file below `/etc/` or `/usr/lib/`.
- The file and every directory from `/` down are owned by root and not
  writable by group or others. They must also be readable by everyone (`o+x`
  on directories, `o+r` on the file), so root and a user reach the same
  verdict.
- No component may be a symbolic link. The file must be a regular file
  (FIFOs are opened non-blocking and refused).
- Everything is checked on open descriptors: `openat` from `/` with
  `O_NOFOLLOW`, then `fstat`. Nothing is checked by path.
- At most 64 KiB, checked before reading and again while reading. At most 8
  levels of nesting: the top-level object is 1, each object or array inside
  adds one.
- Valid UTF-8 JSON, no duplicate keys, a top-level object.
- Every value is a schema key with its type (`bool`, `integer`, `number`,
  `string`, `string_array`). Every object is a branch of a schema key. Any
  other key refuses the whole file. `{}` is valid and locks nothing.
- No writes, no processes, no environment, no logging.

`Trust::system()` is the only trust in a normal build. The `test-trust`
feature (off by default, tests only) adds `Trust::for_tests(uid, root)`: it
trusts another owner and lets a directory stand in for `/`. Any binary that
builds it contains the string `Trust::for_tests:`, so a release check can
refuse a binary where `grep -c 'Trust::for_tests:'` finds it.

## Settings pages

`Trust::manifests()` is the same rule for a Settings page: a file below
`/usr/share/hyprnux/settings.d/`, at most `MAX_MANIFEST_SIZE` (256 KiB).
`read_trusted(path, &trust)` validates the path, walks and checks it as
above, and returns the bytes read from the checked descriptor (`Ok(None)`
when a component does not exist). The caller parses those bytes and never
reopens the path. `Trust::manifests_for_tests(uid, settings_d)` (the
`test-trust` feature) trusts another owner with a stand-in `settings.d`.

`read_capped(file, path, limit)` is the one bounded read behind both: an open
regular file read whole, at most `limit` bytes, refused as `TooLarge` before
a byte is read when its size is already over. A caller that reads a file it
does not trust (no owner or folder check) uses it too, so no file is ever read
without a cap. A path refused for lying outside the trusted prefixes names the
prefixes of the `Trust` in use in its message.

## The bare rule

`owned_and_not_writable(&stat, owner)` is the owner and write-bit rule that
`read_locks` applies to every component: owned by `owner`, and neither group
nor others can write. It is exported for other trust checks. The caller opens
the file or directory race-free itself (an `fstat` on an open descriptor) and
does its own type checks. It takes an `Ownership` (uid and `st_mode`), built
from a rustix `Stat`, a std `Metadata` or spelled out. `GROUP_WRITE`,
`OTHER_WRITE` and `GROUP_OTHER_WRITE` are exported for callers whose rule
differs on purpose.

## A source checkout

`owned_checkout(crate_dir, uid)` is the trust anchor of a dev tier read from
a source checkout `<root>/packages/<crate>`. The crate folder, `packages/`
and the checkout root must each be a real folder (read with
`symlink_metadata`, never followed) that passes `owned_and_not_writable` for
`uid`; `crate_dir` must be absolute and normalized. A refusal
(`CheckoutUntrusted`) names the folder, its level (`CheckoutLevel`) and the
reason (`CheckoutReason`). Folders above the root are not checked, nor
anything below the crate folder, nor the other crates under `packages/` the
dev tier also reads (such as `hyprnux-shell/settings.d`).
`effective_uid()` is the uid callers usually pass.

## Test vectors

`tests/vectors/index.json` lists every vector; `cargo test` runs them all.
Fixtures are built under `$HYPRNUX_POLICY_FIXTURES`, or `tests/fixtures.tmp/`
by default. The runner is `tests/vector_runner/mod.rs`
(`run_all(vectors_dir, fixtures_dir)`): a crate that uses this one runs the
same vectors in its own build with `#[path]` to it.

```json
{
  "schemas": { "store-example": { "sources.aur.enabled": "bool" } },
  "default_candidates": ["/etc/hyprnux/locks.json", "/usr/lib/hyprnux/locks.json"],
  "vectors": [
    {
      "name": "unknown key",
      "schema": "store-example",
      "fixture": [{ "file": "/etc/hyprnux/locks.json", "from": "unknown-key.json" }],
      "expect": { "verdict": "err", "kind": "unknown_key" }
    },
    { "name": "validate '/etcetera/x'", "validate": "/etcetera/x",
      "expect": { "verdict": "err", "kind": "path_outside_prefixes" } }
  ]
}
```

To add a vector, put its file in `tests/vectors/` and add an entry:

- `schema`: a name from `schemas`, or an inline `{ "dotted.key": "type" }`.
- `fixture`: steps run in order in a fresh directory standing in for `/`.
  Missing parent directories are created with mode 0755.
  - `{ "file": P, "from": "x.json" }`, or `"text": "…"`, or `"size": N` (`{}`
    padded with spaces). Optional `"mode": "0644"` (the default).
  - `{ "dir": P }`, optional `"mode"` (default `"0755"`).
  - `{ "symlink": P, "target": "relative/target" }`
  - `{ "fifo": P }`
- `candidates`: optional, defaults to `default_candidates`. Absolute paths
  are placed under the fixture directory; others are passed as they are.
- `owner`: `"self"` (default) or `"other"`, to trust a uid that is not yours.
  `"other"` makes the stand-in `/` itself the wrong owner: a file owned by
  someone else inside trusted directories needs root to set up, so no vector
  covers it.
- `validate`: instead of a fixture, checks one path with `validate_path` and
  the system trust; nothing on disk is touched.
- `expect`: `{ "verdict": "ok", "source": P, "locks": { "dotted.key": value } }`,
  `{ "verdict": "none" }`, or `{ "verdict": "err", "kind": <Error::code()> }`
  (for `validate`, `ok` takes no other field).
- `note`: optional, free text for readers; the runner ignores it.

Every file in `tests/vectors/` must be used by a vector.

## Page attestations

The `attestation` module is the I/O side of the page verifier: it reads the
bytes a decision needs and runs `gpgv`, and the attestation core
(`hyprnux-settings-attest`) takes every decision.

- Root-owned reads (`RootOwned`) use the walk above, from `/`, with the cap
  of each kind of file; a folder's names are listed by path, each file
  then read by descriptor (a name changed in between only makes the page
  body differ from its attestation). A file outside the folders only root
  writes is read by `read_without_links`: the same walk, no owner or mode
  check, a symbolic link anywhere on the path refused. `open_without_links`
  is that walk alone: Settings hashes and runs a declared program or
  script from the descriptor it returns.
- What the verifier reads is named by public functions, so a cache of its
  verdicts keys exactly the same files: `page_body` (the page body of a
  manifest, from its catalogs and bound files), `candidate_paths` and
  `packaged_attestation` (where its attestations are), `certificate_paths`
  (where a publisher's delegation certificate is).
- `gpgv` runs from `/usr/bin/gpgv` with a fixed argv, an empty environment
  (then `PATH=/usr/bin`, `LC_ALL=C`), working directory `/`, a 5-second
  limit; the document goes on standard input and the signature and the
  keyrings in sealed memory files (`-&<n>`, `/proc/self/fd/<n>`), so it
  checks the bytes that are parsed. A signature must be one binary packet
  before `gpgv` runs.
- Status lines: `NEWSIG`, `GOODSIG` and `VALIDSIG` each exactly once, no
  refused line (`BADSIG`, `ERRSIG`, `EXPKEYSIG`, `REVKEYSIG`, `NO_PUBKEY`…),
  `VALIDSIG` by an expected subkey with its primary. The vectors are in
  `tests/attestation/gpgv-status.psv`.
- `GpgvRunner` and `FileSource` are the seams: unit tests never run `gpgv`
  nor read the machine. One ignored test runs the real `gpgv` against a
  throwaway key in a private `GNUPGHOME`
  (`cargo test --test attestation_gpgv -- --ignored`).
