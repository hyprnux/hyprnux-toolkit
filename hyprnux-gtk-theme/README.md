---
title: "hyprnux-gtk-theme"
audience: contributor
---

# hyprnux-gtk-theme

The GTK themes `Hyprnux` (light) and `Hyprnux-dark`: GTK3, GTK4 without libadwaita
(both honor `gtk-theme-name`), plus the bounded Hyprnux layer that libadwaita apps
load through the user's `gtk.css`. It is adw-gtk3 with our design on top. The spec is
[docs/third-party-theming.md](../docs/third-party-theming.md):
we own what shows (the 13 control families and the surfaces),
every other widget is inherited from adw-gtk3 and recolored.

## Layout

```
upstream/            adw-gtk3 src/ at commit 47922ed, untouched (see UPSTREAM.md)
src/gtk3/            our SCSS: entry files, _theme.scss, _named-colors.scss, _hx.scss,
                     one partial per control-family group, and _default-apps.scss
                     (the apps Hyprnux ships: Nemo)
src/gtk4/            gtk.css (entry) and hyprnux-layer.css (one CSS section per family)
src/index.theme.in   index.theme template
values/defaults.json built-in values (derived from hyprnux-ui, see below)
tools/               generators, values writer, upstream and window-control size checks
meson/<theme>/       per-theme build dirs (a target cannot be installed twice)
meson.build          builds and installs both themes
```

`_tokens.scss` and `hyprnux-defaults.css` are generated from `values/defaults.json`
into the build directory at build time; nothing generated is committed.

## Build

Needs `meson`, `ninja`, `dart-sass` (`sass`) and Python 3.

```bash
meson setup build hyprnux-gtk-theme --prefix=/usr
meson compile -C build
meson test -C build
DESTDIR=$PWD/stage meson install -C build
```

Bench build (never install to `/usr`): configure with `--prefix=<scratch dir>`, run
`meson install`, and pass the same prefix to `tools/write-values.py --bench-config --prefix`.

Installed: `share/themes/{Hyprnux,Hyprnux-dark}/` with `index.theme`,
`gtk-3.0/{gtk.css,gtk-dark.css,assets}` and `gtk-4.0/{gtk.css,gtk-dark.css,
libadwaita.css,libadwaita-tweaks.css,hyprnux-defaults.css,hyprnux-layer.css,assets}`,
and the adw-gtk3 license under `share/licenses/`.

## Values contract

Nothing is hard-coded: every color is a runtime-overridable value. Both toolkits ship
the same defaults (`values/defaults.json`, written by `tools/sync-defaults.py` from the
generator's own `--theme-values` output) so the theme looks right with no values file, and the generator
(`hyprnux-desktop-sync`) writes the user's values files. The contract is in the spec;
in short:

- **GTK4 / libadwaita**: `--hx-*` custom properties (`--hx-accent-strong`,
  `--hx-surface-regular`, `--hx-radius-medium`, ...). The theme's `hyprnux-defaults.css`
  defines them, the user's `gtk-4.0/hyprnux.css` overrides them.
- **GTK3**: named colors `@hx_<mode>_<key>` (`@hx_dark_accent_strong`). The theme
  defines the defaults of its own variant, the user's `gtk-3.0/hyprnux.css` overrides
  them. adw-gtk3's own named colors (`window_bg_color`, `accent_bg_color`, ...) are
  mapped onto them in `src/gtk3/_named-colors.scss`. Radii are baked at build time
  (roundness 1.0): GTK3 CSS has no `var()`. For another roundness the generator
  appends the theme's radius rules at the chosen radii to `gtk-3.0/hyprnux.css`;
  `tools/gen-radius-layer.py` makes that template from the compiled theme (into
  `hyprnux-desktop-sync/src/gtk3-radius-layer.css`), and the meson test
  `radius-layer-current` fails when it is stale.

GTK3 resolves a named color through the whole provider cascade and the
highest-priority definition wins, and a named color defined from another named color is
resolved lazily. So the user's file (USER priority) redefining `hx_dark_accent_strong`
changes `accent_bg_color`, and every rule and `mix()`/`alpha()` built on it. Checked
with a real GTK3 process (no window) with the theme installed and a values file
overriding two colors. Two details found on the way: a later `@define-color` of the same
name in the same stylesheet replaces the earlier one (that is how we override
upstream's), and GTK3 CSS does not parse `#RRGGBBAA`, so every value is written as
`rgba()`.

`tools/write-values.py` is the reference of the values files (the Rust generator
ports it):

```bash
tools/write-values.py values.json "$XDG_CONFIG_HOME"        # gtk-{3,4}.0/hyprnux.css only
tools/write-values.py --bench-config "$XDG_CONFIG_HOME" --dark   # bench sandbox, defaults
```

`--bench-config` also writes a sandbox `gtk.css` for each toolkit (importing the values
file and, for GTK4, the layer from the install prefix) and `settings.ini`. In the bench,
select the theme with `GTK_THEME=Hyprnux-dark` and use sandboxed `XDG_CONFIG_HOME`,
`XDG_DATA_DIRS=<prefix>/share:/usr/share` and `GSETTINGS_BACKEND=memory`: on Wayland
GTK3 takes the theme from GSettings before `settings.ini`.

## Working on the theme

- GTK3: edit the family partial in `src/gtk3/` (one per family group, listed in
  `_theme.scss`). Use `hx()`, `hx-alpha()`, `hx-mix()` from `_hx.scss` for colors and
  `tokens.$radius-*` for radii; never a literal color. Partials are `@use`d with an
  `hx-` alias because upstream has partials of the same name.
- GTK3 content cards: a view reads as a rounded Regular card (medium radius, 1px
  `border_subtle` edge). The card is painted by the container that frames it, a
  `scrolledwindow.frame` or a `frame`, and the views inside are transparent (`_surfaces`).
  Selectors inside a card are descendant selectors, never `>`: GtkTreeView and
  GtkIconView paint through nested nodes of their own name, so `scrolledwindow > treeview`
  never matches what is drawn. A tree view never gets a radius (it would round every
  cell); sidebar and list rows, which are widgets, take the nav-item pill of hyprnux-ui
  (accent at 18%, medium radius, primary text).
- `src/gtk3/_default-apps.scss`: the one place with per-app selectors, for apps Hyprnux
  ships by default (today Nemo: pane card, places sidebar, path bar). Every selector must
  stay harmless if the app changes its widget tree (it stops matching), and there is no
  rule for an app Hyprnux does not ship. Not named `_apps.scss`: Sass would resolve
  upstream's `@use 'apps'` to it.
- GTK4 / libadwaita: edit the family section in `src/gtk4/hyprnux-layer.css`, plain CSS
  over `var(--hx-*)`. Generic selectors only, no per-app rules.
- Changing a default value: change it in the generator (`hyprnux-desktop-sync`,
  `hyprnux-appearance`), then run `tools/sync-defaults.py`, then rebuild.
  The script feeds the generator's `--theme-values` the shipped-defaults request and
  writes `values/defaults.json` and `hyprnux-qt-style/src/defaults.json`. It uses
  `--generator PATH` if given, else builds the generator with `cargo build --release
  --manifest-path hyprnux-desktop-sync/Cargo.toml` into `$CARGO_TARGET_DIR`
  when set, else into this package's ignored `target/` (never hyprnux-desktop-sync's
  own `target/`, which a dev desktop may be running). `--check` fails when either copy
  is stale.

## GIMP

GIMP 3 draws with its own theme unless told otherwise. `gimp/gimprc` is installed as
`/usr/share/hyprnux/gimp/3.0/gimprc`, next to a link to every other file of
`/etc/gimp/3.0`, and the drop-in `hyprland/hyprnux-gtk-theme.lua` (installed as
`/usr/share/hyprnux/hyprland.d/40-hyprnux-gtk-theme.lua`) points `GIMP3_SYSCONFDIR` at that
folder for the session: GIMP then uses its "System" theme (the Hyprnux GTK theme draws its
window buttons and colors) with the desktop's light/dark. A choice made in GIMP's
Preferences still wins. On a Hyprnux session GIMP no longer reads `/etc/gimp/3.0/gimprc`:
an administrator's changes there are ignored, and go in this folder's `gimprc` instead.
Removed during a session, the package leaves the variable set until the session is opened
again. `tools/check-gimp-sysconf.py` fails when GIMP ships a file the folder has no link
to, or a link is dead: the package test (GIMP installed) requires GIMP, `check()` (no GIMP
in its chroot) only reports that nothing was compared.

## Upstream

`upstream/` is adw-gtk3 (LGPL-2.1) and is never edited. See [UPSTREAM.md](UPSTREAM.md)
for the commit and how to rebase; `meson test` fails when upstream's list of partials
changes.

## Packaging

The package is built by Hyprnux's packaging tooling from an exported folder
(not part of this repository): it builds from the last commit, never from a
git checkout, and its `check()` runs the meson tests and asserts the installed
files. The recipe (`PKGBUILD`) is in the hyprnux-packages repository.

```bash
HYPRNUX_PACKAGES_DIR=/path/to/hyprnux-packages tests/run-tests.sh  # throwaway archlinux:base-devel container: makepkg, pacman -U, asserts the installed files
```

`tests/run-tests.sh` needs Docker, network access and a checkout of
hyprnux-packages, which holds the recipe (`PKGBUILD`); without
`HYPRNUX_PACKAGES_DIR` it is skipped.
