# Upstream: adw-gtk3

`upstream/` is an untouched copy of the `src/` directory of
[adw-gtk3](https://github.com/lassekongo83/adw-gtk3), plus its `LICENSE`.

| | |
|---|---|
| Project | adw-gtk3 |
| Version | v6.5 |
| Commit | `47922ed` |
| License | LGPL-2.1 (`upstream/LICENSE`) |

## Rules

- We never edit anything under `upstream/`. Every change lives in `src/`, where our
  entry files `@use` the upstream partials and then our override partials.
- The LGPL license and attribution stay in the package and are installed with it
  (`share/licenses/hyprnux-gtk-theme/LICENSE.adw-gtk3`).

## How to rebase on a new adw-gtk3

1. Clone adw-gtk3 at the new tag or commit.
2. Replace the content of `upstream/` with its `src/` (delete first, so removed files
   go away) and refresh `upstream/LICENSE`.
3. Update the table above.
4. Run `meson test -C <builddir>`: `check-upstream-entries` fails when upstream's
   entry files (`sass/gtk.scss`, `sass/gtk-dark.scss`) list different partials from
   our `src/gtk3/_theme.scss`. Mirror the change there.
5. Rebuild and look at the gallery (`gallery/`): a family that broke goes to the
   matching `src/gtk3/_*.scss` partial or, if upstream changed the structure
   under it, is fixed there, never in `upstream/`.
