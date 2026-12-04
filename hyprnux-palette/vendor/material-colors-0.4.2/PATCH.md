# Vendored `material-colors` 0.4.2

Vendored verbatim from crates.io (`material-colors = "0.4.2"`, MIT OR
Apache-2.0), unmodified. `src/`, `tests/`, `README.md` and both `LICENSE-*`
files are copied as-is from the published crate; `Cargo.toml` here is the
original (`Cargo.toml.orig`) rather than crates.io's registry-normalized
form.

## Why vendored instead of a normal crates.io dependency

- Single maintainer (`Aiving/material-colors` on GitHub, ~45 stars).
- No crates.io release since **2024-08-08** (0.4.2); `main` on GitHub has
  already moved its MSRV past what's published. Not abandoned, but not on a
  release cadence we can depend on for fixes.
- We depend on internals (`quantize::{Quantizer, QuantizerCelebi}`,
  `score::Score`, `scheme::Scheme`'s exact field set) closely enough that an
  unreviewed upstream release landing underneath us is riskier than owning
  the pin.

Vendoring means we control exactly when/if we take a new upstream version,
and can carry our own fixes if a bug surfaces before upstream ships one.

## Feature selection

Hyprnux depends on this vendored copy with `default-features = false,
features = ["std"]` (see `../../Cargo.toml`). Default features are already
just `["std"]` upstream -- the "image" feature (which would pull in `image`
with encoder support enabled, i.e. `ravif`/`rav1e`/AV1 encode, `tiff`,
`exr`, ~60 extra crates) is opt-in only and never requested here.
`hyprnux-palette` decodes wallpapers itself with a separate, decode-only
`image` dependency (`default-features = false, features = ["jpeg", "png",
"webp"]`) and feeds pixels straight to `QuantizerCelebi`/`Score`, replicating
what the vendored crate's own feature-gated `src/image.rs` does, without
requiring that feature.

## Patches

None yet. This is the unmodified 0.4.2 source. If/when we need a fix ahead
of an upstream release, document it here with the same rationale + rejected
alternatives structure as `hyprnux-ui/vendor/iced_wgpu-0.14.0/PATCH.md`.
