# hyprnux-toolkit

The shared libraries every other Rust component of Hyprnux builds on, with the theme and font files that go with them. One tag covers all of them.

This repository holds code only. The recipes that build its packages live in the `hyprnux-packages` repository.

## What it holds

- Crates: `hyprnux-appearance`, `hyprnux-desktop-sync`, `hyprnux-font-scan`, `hyprnux-i18n`, `hyprnux-icons`, `hyprnux-keylabels`, `hyprnux-palette`, `hyprnux-policy`, `hyprnux-rootfs`, `hyprnux-settings-attest`, `hyprnux-settings-provider`, `xdg-desktop-portal-hyprnux`, and `hyprnux-ui`, the iced toolkit, with its vendored `iced_wgpu` renderer.
- Theme and font files: `hyprnux-cursors`, `hyprnux-fonts`, `hyprnux-gtk-theme` and `hyprnux-qt-style`.
- `tools/design-tokens`: writes the design tokens of `hyprnux-ui` to a JSON file for the shell.

## Licenses

A folder with a `Cargo.toml` keeps the license that manifest names. The four folders without one, and the third-party files included:

| Folder | License | License text |
|---|---|---|
| `hyprnux-cursors` | MIT | `LICENSE-MIT` |
| `hyprnux-qt-style` | MIT | `LICENSE-MIT` |
| `hyprnux-fonts` | OFL-1.1 | `hyprnux-ui/assets/fonts/OFL-DMSans.txt` |
| `hyprnux-gtk-theme` | MIT and LGPL-2.1-or-later | `LICENSE-MIT` and `hyprnux-gtk-theme/upstream/LICENSE`; `hyprnux-gtk-theme/LICENSE-NOTICE` says which files each covers |
| `hyprnux-ui/src/icons/phosphor/` (Phosphor Icons font) | MIT | `hyprnux-ui/src/icons/phosphor/LICENSE` |

The `LICENSE-*` files at the top hold the license texts the crates refer to.

## Use it from Cargo

A component names the toolkit by its URL and a tag. A component that builds iced also takes the vendored renderer from the same tag:

```toml
[dependencies]
hyprnux-ui = { git = "https://github.com/hyprnux/hyprnux-toolkit", tag = "vX.Y.Z" }

[patch.crates-io]
iced_wgpu = { git = "https://github.com/hyprnux/hyprnux-toolkit", tag = "vX.Y.Z" }
```

## Install the packages

The packages built from this code install with pacman from the Hyprnux repository, once it is added (next section).

## Add the Hyprnux repository

Hyprnux has its own pacman repository, named `hyprnux-testing`. It is signed, so pacman can check every package. You add it once per machine, in three steps:

1. **Show the key and check the fingerprint.** Get the repository key and look at it:

   ```bash
   curl -fsSLO https://www.hyprnux.org/hyprnux.gpg
   gpg --show-keys hyprnux.gpg
   ```

   `pub` is the first line of the key's description; the line under it must read:

   ```text
   BF3FA18AE63F226028A83A2E3DA59F85B9821E2C
   ```

   That line is the key's fingerprint, its identifier. If yours is different, stop.

2. **Trust the key.** Tell pacman to trust it:

   ```bash wrap
   sudo pacman-key --add hyprnux.gpg
   sudo pacman-key --lsign-key BF3FA18AE63F226028A83A2E3DA59F85B9821E2C
   ```

3. **Add the repository to `pacman.conf`.** Add this to `/etc/pacman.conf`, above the line `[core]`. Hyprnux's own packages are found first, because pacman takes a package from the first repository that has it.

   ```ini
   [hyprnux-testing]
   SigLevel = Required DatabaseRequired
   Server = https://repo.hyprnux.org/$repo/os/$arch
   ```
