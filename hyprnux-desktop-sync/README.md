---
title: "hyprnux-desktop-sync"
audience: contributor
---

# hyprnux-desktop-sync

Makes GTK, Qt, Zen Browser and Hyprland follow the Hyprnux fonts,
dark/light theme, icon and cursor themes, window shape, and
the Hyprnux colors through the values contract. It
turns the effective `appearance.json` (plus an optional Material You palette
and Zen profile list) into the list of settings those toolkits read.

**The generator never writes a file, runs a command, or reads the
environment.** Every `generate`/`generate_from`/`render_*` function is pure.
In its generator mode the binary reads stdin and writes stdout, and loads the
palette file and `~/.zen/profiles.ini` only for the two optional stdin keys
described below. Only the two commands of
[Settings file and commands](#settings-file-and-commands) read settings
files: `--config`, which only reads, and `--apply-system`, the only one
that writes (the `config` and `system_apply` modules).

Colors come from one resolved model, the values contract
(`docs/third-party-theming.md`, "What is the values file?"; `ThemeValues` in
`src/values.rs`): 29 colors for the dark **and** the light mode, plus `glass`,
`mode`, `exceptions` and the three radii. The accents, text, borders, overlays,
status and window chrome are
[`hyprnux-appearance`](../hyprnux-appearance)'s
`color::semantic::SemanticColors::for_appearance` (`resolve_for` with
the inputs the appearance gives, the same helper the desktop portal uses), and
the five surface tiers are
its `surface` module (the glass tint at each tier's alpha, or the opaque
floors), the exact numbers every `hyprnux-ui` app renders, so third-party apps
recolor to the identical palette. Every output below is rendered from that
one model. This crate's only dependency besides `serde`/`serde_json` is
`hyprnux-appearance`.

- **hyprnux-shell** applies the ops for the user: `gsettings set`,
  INI key merges and the Hyprland file, under `$XDG_CONFIG_HOME`, and the
  X11 apps' `Xft.dpi` with `xrdb` (from `xorg-xrdb`).
- **hyprnux-settings** applies `render_system`'s plan to `/etc` for every
  account, through its `pkexec` writer. `hyprnux-desktop-sync
  --apply-system` does the same when run as root.

## API

```rust
pub fn generate(appearance: &serde_json::Value, dark: Option<bool>) -> Vec<Op>;
pub fn generate_from(inputs: &Inputs<'_>) -> Vec<Op>;  // generate's full form: palette + Zen profiles
ResolvedDesktop::resolve(appearance, dark)             // icon/cursor themes, cursor size, window radius, decoration layout
pub fn render_ini(file: &str, ops: &[Op]) -> String;   // a whole INI file, with MANAGED_HEADER
pub fn render_dconf_keyfile(ops: &[Op]) -> String;     // /etc/dconf/db/local.d/50-hyprnux
pub fn render_system(ops: &[Op]) -> SystemPlan;        // every /etc file + dconf_update
pub fn dconf_profile() -> String;
pub fn dconf_profile_reads_local(existing: &str) -> bool;
pub fn is_hyprnux_owned(content: &str) -> bool;        // first line == MANAGED_HEADER
pub fn parse_zen_profiles_ini(ini_text: &str, home: &str) -> Vec<String>;

// These read or write files (see "Settings file and commands"):
ConfigPaths::under(root: &Path, config_home: Option<&Path>, state_home: Option<&Path>) -> ConfigPaths;
ConfigPaths::from_env(root: &Path) -> ConfigPaths;      // the XDG folders of this process
ConfigPaths::files(&self) -> Vec<&Path>;                // the four layer files, the lowest first
pub fn load_config(paths: &ConfigPaths) -> Loaded;      // the five layers, reads only
pub fn move_shell_desktop_sync(shell_user: &Path, own_user: &Path, marker: &Path) -> MoveOutcome; // not called yet
pub fn system_switches(paths: &ConfigPaths) -> SystemSwitches; // enabled/targets from /etc alone
config::{defaults, layers, system_layers, resolve, deep_merge, read_bounded, rooted};
system_apply::{plan_system_apply, apply_system_plan, system_wants, effective_uid, SystemTarget};
```

`dark: None` leaves out every dark/light op — including the whole `colors`
and `zen` targets — and keeps the fonts. Use it for `/etc` while the theme is
automatic. `dark: None` also keeps the `terminal` include line: it is
emitted whatever `dark`, the appearance and the Zen profiles are; foot's
light/dark line and signal need a `dark` answer. The `code` ops
are emitted whatever the inputs are too.

`Inputs::x11` (`Option<X11Scale>`) adds the `xrdb` op for `Xft.dpi`, last;
`generate` passes `None`, so the system plan never sees it.

`generate` is `generate_from` with no palette and no Zen profiles —
`hyprnux-ui`'s re-export and `hyprnux-settings`' system plan call it; the
binary calls `generate_from` directly once it has read the richer stdin
payload below.

Op JSON (serde, `kind`-tagged). Every op carries a `target`, the output
switch it belongs to, so the writer can turn outputs on and off one by one:
`fonts`, `theme` (dark/light), `icons`, `cursor`, `shape`, `hyprland`
(desktop.lua), `colors` (GTK `hyprnux.css`, the Qt style's values file),
`zen` (Zen Browser's accent), `terminal` (foot's `include=`
line, and its light/dark line and signal), `code` (Code
following the light/dark mode), `xwayland` (the X11 apps' scale,
`Xft.dpi`). The shell only applies a target it lists (`KNOWN_TARGETS`), so a
new target does nothing until it is listed there: `terminal`, `code` and
`xwayland` must be.

```json
{"kind": "gsettings", "target": "fonts", "schema": "org.gnome.desktop.interface", "key": "font-name", "value": "'DM Sans, 10.5'"}
{"kind": "ini", "target": "fonts", "file": "gtk-3.0/settings.ini", "group": "Settings", "key": "gtk-font-name", "value": "DM Sans, 10.5", "notify": false}
{"kind": "file", "target": "hyprland", "base": "config", "path": "hypr/hyprnux/desktop.lua", "content": "..."}
{"kind": "file", "target": "cursor", "base": "data", "path": "icons/default/index.theme", "content": "[Icon Theme]\nInherits=Hyprnux-White\n"}
{"kind": "file", "target": "colors", "base": "config", "path": "gtk-4.0/hyprnux.css", "content": ":root { --hx-radius-small: 8px; ... }"}
{"kind": "file", "target": "colors", "base": "state", "path": "hyprnux/qt-style.json", "content": "{\n  \"version\": 1, ..."}
{"kind": "ini", "target": "colors", "file": "gtk-4.0/settings.ini", "group": "Settings", "key": "gtk-enable-animations", "value": "false", "notify": false}
{"kind": "line", "target": "colors", "base": "config", "file": "gtk-4.0/gtk.css", "marker": "hyprnux-managed-gtk4-colors-import", "line": "@import url(\"hyprnux.css\"); @import url(\"file:///usr/share/themes/Hyprnux/gtk-4.0/hyprnux-layer.css\"); /* hyprnux-managed-gtk4-colors-import */", "position": "start"}
{"kind": "line", "target": "zen", "base": "home", "file": ".zen/abcd.Default (release)/user.js", "marker": "hyprnux-managed-zen-accent", "line": "user_pref(\"zen.theme.accent-color\", \"#4D8FEB\"); // hyprnux-managed-zen-accent", "position": "end"}
{"kind": "line", "target": "terminal", "base": "config", "file": "foot/foot.ini", "marker": "include=/usr/share/hyprnux/foot/hyprnux.ini", "line": "include=/usr/share/hyprnux/foot/hyprnux.ini", "position": "start"}
{"kind": "line", "target": "terminal", "base": "config", "file": "foot/foot.ini", "marker": "# Hyprnux: follows the light/dark switch", "line": "initial-color-theme=light # Hyprnux: follows the light/dark switch", "position": "start"}
{"kind": "hyprctl", "target": "cursor", "args": ["setcursor", "Hyprnux-White", "24"]}
{"kind": "signal", "target": "terminal", "process": "foot", "signal": "USR2"}
{"kind": "jsonkey", "target": "code", "base": "config", "dir": "Code - OSS/User", "file": "Code - OSS/User/settings.json", "key": "window.autoDetectColorScheme", "value": "true", "unlessKeys": ["workbench.colorTheme"]}
{"kind": "xrdb", "target": "xwayland", "resource": "Xft.dpi", "value": "192"}
```

- `ini.notify`: always `false` (it was `true` for the KDE files, which are
  gone; the field stays so a consumer's parser keeps the same shape).
- `ini.group`: the section name as it is spelled on disk (`Settings` for
  GTK's `settings.ini`).
- `file.base`: `config` (`$XDG_CONFIG_HOME`), `data` (`$XDG_DATA_HOME`),
  `state` (`$XDG_STATE_HOME`, for the Qt style's
  `hyprnux/qt-style.json`) or `home` (`$HOME`, for the
  `zen` target's `user.js`, the one file this crate writes outside the XDG
  base directories). All four are owned by Hyprnux and removed when the
  target is turned off.
- `line`: one marked line in a user file; `line` contains `marker`. Restore
  removes the line carrying `marker` instead of restoring a value.
  `position` is `start` (the `gtk.css` `@import`s, and foot's `include=` and
  `initial-color-theme=` lines, which only count in the main section at the
  top of `foot.ini`) or `end` (the Zen `user.js` accent line).
- `hyprctl`: a `hyprctl` call for the user tier only (e.g. `setcursor`, so
  cursor-shape clients switch at once).
- `signal`: a signal for the running processes of one program, of
  the user's own account only, for a setting the program only switches live
  on a signal (foot's light/dark colors: `USR1` dark, `USR2` light). `process`
  is the exact process name, `signal` its name without `SIG`. The writer sends
  it as that user (`pkill --signal <signal> -x -U <uid> <process>`, never as
  root), when its value changes or on its first pass; no running process is
  not an error. Its identity is `process`, its value `signal`; a restore
  sends nothing. User tier only.
- `jsonkey`: one top-level key of a user's JSON settings file
  (it may be JSONC: comments, trailing commas), added only where the user
  has none. `file` and `dir` are relative to `base`, and `dir` must already
  exist: the writer never creates it (it is the folder of an app the user
  has started). `value` is JSON text. The writer inserts `"key": value` only
  when neither `key` nor any of `unlessKeys` is a top-level key of the file,
  keeps every other character of the file, and writes nothing on any doubt
  (unreadable or invalid file, a link, not the user's); a key the user has,
  whatever its value, is never touched. Its identity is `base` + `file` +
  `key`; a restore removes the member it inserted, if still unchanged. User
  tier only.
- `xrdb`: one resource of the running Xwayland's X resource database
  (`Xft.dpi`, the X11 apps' font DPI; `value` is the decimal integer DPI).
  The database lives in the Xwayland server, not in a file, so the writer
  merges it again on every pass (`xrdb -nocpp -merge`), not only when
  `value` changes. Before the first apply it keeps the previous value
  (`xrdb -query`, or none); a restore merges that value back, or, with none,
  loads the database again without the `Xft.dpi` line (never
  `xrdb -remove`). With no X display (`DISPLAY` empty) the op is neither
  applied nor restored. Its identity is `resource`, its value `value`. User
  tier only.

| `target` | What it turns on/off |
|---|---|
| `fonts` | GTK/Qt/Hyprland font family/size ops |
| `theme` | dark/light-only ops (`color-scheme`, `gtk-theme`, `gtk-application-prefer-dark-theme`, GTK 4's `gtk-interface-color-scheme`) |
| `icons` | icon-theme ops |
| `cursor` | cursor theme/size ops, `icons/default/index.theme`, `hyprctl setcursor` |
| `shape` | window-shape ops (roundness, decoration layout) |
| `hyprland` | `desktop.lua` (fonts + shape data Hyprland reads) |
| `colors` | GTK3/GTK4 `hyprnux.css`, the Qt style's `qt-style.json` and the `gtk.css` `@import` lines that pull the GTK files in. Under Reduce motion also gsettings `enable-animations false` and `gtk-enable-animations=false` in both GTK `settings.ini`; without it those ops are left out, so the writer restores the user's own values |
| `zen` | Zen Browser's `user.js` accent line, one per profile |
| `terminal` | foot's `include=` line pulling Hyprnux's terminal defaults (`/usr/share/hyprnux/foot/hyprnux.ini`) into `~/.config/foot/foot.ini`; with a `dark` answer, foot's `initial-color-theme=` line in the same file and the signal that switches the open foot windows |
| `code` | `"window.autoDetectColorScheme": true` in the `User/settings.json` of Code - OSS, Code and VSCodium, so Code follows the light/dark mode; only where neither that key nor `workbench.colorTheme` is set |
| `xwayland` | the `xrdb` op for `Xft.dpi`, so X11 apps under XWayland (Hyprland's `force_zero_scaling` leaves them unscaled) draw their text at the screen's scale; only with stdin's `x11Scale` |

- `gsettings` values are GVariant text, usable as-is by `gsettings set` and in
  a dconf keyfile.
- `ini` values are raw and INI-safe by construction (see "Families"), so
  key merges need no escaping. `file` is relative to
  `$XDG_CONFIG_HOME`.
- `file`, `line`, `hyprctl`, `signal` and `jsonkey` ops are per-user only; `render_system` ignores them. `desktop.lua`
  starts with `DESKTOP_LUA_MARKER` and is data only (`return { … }`): the
  Hyprnux base config loads it with an empty environment and applies its
  keys, `group.groupbar.font_family`, `group.groupbar.font_size`,
  `misc.font_family` and `decoration.rounding`: **hyprnux-config's
  loader must add that last key**. It may also carry
  `cursor = { theme = "…", size = N }` (the resolved `cursorTheme`, the
  clamped `cursorSize`), present only when stdin's `hyprlandCursor` is
  `true` (see "Binary"), so the base config can apply the user's cursor at
  startup instead of a hard-coded one.

## Binary

```
echo '{"appearance": {...}, "dark": true, "palette": null, "zenProfiles": null}' | hyprnux-desktop-sync
```

Prints `{"ops": [...]}` and exits 0. A missing `appearance` means defaults, a
missing `dark` means `null`. Stdin that isn't a JSON object, or a `dark` that
isn't `true`/`false`/`null`: one line on stderr, nothing on stdout, exit 2.

Two more keys, both optional, both read only when `dark` isn't
`null`:

- `palette`: a Material You palette object, the same shape
  `$XDG_STATE_HOME/hyprnux/palette.json` has (see `hyprnux-appearance`'s
  `appearance::palette` module doc) — used only when the effective
  `appearance.colorScheme.source` is `"wallpaper"`. **Absent**: `main.rs`
  loads `$XDG_STATE_HOME/hyprnux/palette.json` itself
  (`hyprnux_appearance::appearance::palette::load_palette`, which reads
  `palette_source_path()`: `HYPRNUX_PALETTE_FILE` instead when that QA
  override is set). A missing or broken file means no palette. **`null` or a
  malformed object**: no palette (never falls back to disk) — same as if
  `colorScheme.source` were `"accent"`.
- `zenProfiles`: an array of Zen Browser profile directories, relative to
  `$HOME` (e.g. `[".zen/abcd.Default (release)"]`) — one `zen` op per entry.
  **Absent**: `main.rs` reads `$HOME/.zen/profiles.ini` itself and parses it
  with [`parse_zen_profiles_ini`] (a missing file means no profiles).
  **`null`, a non-array, or `[]`**: no Zen ops at all, never discovered from
  disk.

`glass`: `true`/`false`, whether the compositor gives windows glass
(hyprglass loaded). **Absent**: `true`. Anything else: exit 2 like `dark`.
`false` makes the surface colors the opaque floors.

`hyprnux-desktop-sync --theme-values` reads the same request (`appearance`,
`palette`, `glass`; `dark`, `zenProfiles` and the X11 keys below are
ignored) and prints the
values contract JSON instead of the ops. `echo '{"appearance": {},
"palette": null}' | hyprnux-desktop-sync --theme-values` prints the defaults
the GTK theme's `sync-defaults.py` derives its `defaults.json` from.

One more optional key, read whatever `dark` is:

- `hyprlandCursor`: exactly `true` adds the `cursor` block to
  `desktop.lua`, so Hyprland's own cursor is the user's from startup. The
  shell passes `true` when the user has chosen a cursor and its theme is
  installed (the same rule its CursorSync follows for the live desktop,
  independent of the `cursor` target, which covers GTK/Qt apps), so the base
  config never applies a theme that isn't there. **Absent or not `true`**:
  no `cursor` block, `desktop.lua` byte-identical to the file without it.
- `motionBounce`: the shell's Bounce setting, `"none"`,
  `"subtle"` or `"strong"` exactly, adds `bounce` to `desktop.lua`'s
  `motion` block, so Hyprland's window springs follow it. **Absent or any
  other value**: no `bounce` (an unknown value is never written), and the
  base config keeps `subtle`.

Three more optional keys for the X11 apps' scale, read whatever `dark` is.
Unlike the keys above, a wrong type is an error: one line on stderr,
nothing on stdout, exit 2, like `glass`.

- `x11Scale`: `{"mode": "auto"}` or `{"mode": "fixed", "value": <number>}`
  adds the `xrdb` op for `Xft.dpi`, last of all. **Absent or `null`**: the
  scale is off, no `xrdb` op (so the writer restores the previous value).
- `screenScales`: the scales of the enabled screens (`hyprctl -j monitors`),
  an array of numbers. **Absent**: no screen known.
- `xwaylandZeroScaling`: Hyprland's `xwayland:force_zero_scaling`
  (`hyprctl -j getoption`), `true`/`false`. **Absent**: `true`, the Hyprnux
  default.

The DPI is 96 per unit of scale, rounded. `auto`: `round(96 × the largest
screen scale)`, screens with a scale of zero or less left out; `96` when
`xwaylandZeroScaling` is `false` (Hyprland then scales X11 windows itself,
and a larger `Xft.dpi` would scale their text twice); no op when no screen
is known. `fixed`: `round(96 × value)`, the value clamped to `1.0..=3.0`
(`1.5` gives `144`).

`desktop.lua`'s `motion` block also gets `reduce = true` when
`appearance.json`'s `reduceMotion` is exactly `true` (the base
config turns Hyprland's animations off). The block is left out entirely
when it would be empty, so the file keeps its bytes.

`desktop.lua` ends with `appmenu = { gtk3_titlebars = false }` when a GTK3
title bar would show nothing: no buttons (`windowControls` other than
`"always"`, or `windowControlsStyle` `"none"`) and no title
(`showWindowTitle` not `true`). The base config passes it on to the
hyprnux-appmenu plugin, and GTK3 apps without a header bar then open without
a title bar. Otherwise the block is left out and the bar stays. `"auto"`
(floating windows only) counts as hidden here: GTK3 picks its bar once, when
the window is created, and Hyprland tells every window it is tiled and
maximized, so a floating window cannot be told apart. Apps started afterwards
follow a change.

## Settings file and commands

The desktop sync has its own settings file, `desktop-sync.json`.
Before, its settings were the `desktopSync` key of the shell's config. For
now the Settings app's page still writes that key: in
`~/.config/hyprnux-shell/config.json`, and in
`/etc/hyprnux-shell/config.json` for "All accounts".

**Which file to edit.** Pick one place per account and keep to it:

- **With the Settings app**: the page writes the `desktopSync` key of the
  shell's config. Leave `desktop-sync.json` alone.
- **By hand**: `~/.config/hyprnux/desktop-sync.json` for your account,
  `/etc/hyprnux/desktop-sync.json` for every account on the machine. Both
  are optional.

Do not use both for the same account: a key written by hand in
`~/.config/hyprnux/desktop-sync.json` wins over what the Settings page
writes, so a change made in the page then shows no effect for that key.

| File | For | Written by |
|---|---|---|
| `/etc/hyprnux/desktop-sync.json` | every account on the machine | you, by hand |
| `~/.config/hyprnux/desktop-sync.json` | your account (under `$XDG_CONFIG_HOME` when it is an absolute path) | you, by hand |
| `desktopSync` in `/etc/hyprnux-shell/config.json` | every account on the machine | the Settings page ("All accounts") |
| `desktopSync` in `~/.config/hyprnux-shell/config.json` | your account | the Settings page |

Each `desktop-sync.json` is one JSON object. The settings sit under its `desktopSync` key,
like the pet's `pets.json` keeps them under `pets`:

```json
{
  "desktopSync": {
    "enabled": true,
    "targets": { "zen": true, "terminal": true },
    "x11Scale": "fixed",
    "x11ScaleValue": 1.5
  }
}
```

- **Only what you change.** A missing key keeps the value of the layer
  below, so a file may hold one setting or all of them. Objects such as
  `targets` merge key by key; anything else replaces.
- **A wrong value** is read as the built-in default: `enabled` and each
  target must be `true` or `false`, `x11Scale` one of `"auto"`, `"fixed"`,
  `"off"`, and `x11ScaleValue` a number, held to `1.0`-`3.0`.
- **Unknown keys** are kept and passed on as they are.
- **`version`** at the top is reserved. Absent means 1; another value makes
  the file a broken file.
- **A missing file** adds nothing, nor does a shell config without a
  `desktopSync` object.
- **A broken file** that is there (it cannot be read, is not JSON or not a
  JSON object, is empty, larger than 64 KiB or 1 MiB for a shell config, not
  a regular file, or has a `desktopSync` that is not an object) fails the
  command: exit 3, one line on stderr naming the file and why, nothing on
  stdout. It is never replaced by the defaults, so a typo, or a file read
  halfway through a write, never turns on what was turned off: the caller
  keeps what it had. Nothing rewrites the file.

**Layers**, the later one winning, one setting at a time:

1. the built-in defaults (`config::defaults()`, the values the shell's
   `default.json` had under `desktopSync`);
2. the `desktopSync` key of `/etc/hyprnux-shell/config.json`, read only;
3. `/etc/hyprnux/desktop-sync.json`;
4. the `desktopSync` key of `~/.config/hyprnux-shell/config.json`, read only;
5. `~/.config/hyprnux/desktop-sync.json`.

All five are read at every run. Layers 2 and 4 are where the Settings page
writes, so they are always read, and a change there is seen at the next
run.

**No command changes the shell's config.** The code holds a one-time move
(`move_shell_desktop_sync`), modelled on the pet's move of its `pets` keys
(the same move, with a marker): it would merge the `desktopSync` keys of
`~/.config/hyprnux-shell/config.json` under those of
`~/.config/hyprnux/desktop-sync.json`, make the marker
`$XDG_STATE_HOME/hyprnux/desktop-sync/shell-desktop-sync-moved`, and stop
reading layer 4. It is **not active**: no command calls it, so nothing
writes `desktop-sync.json` or the marker for you, and the shell's config is
only ever read. A marker left on disk by an earlier build changes nothing.
The move will be turned on once the Settings page writes
`desktop-sync.json` instead of the shell's key. Until then a move would
hide what the page writes.

**`--config`** reads the layers, writes nothing, and prints the settings
and the files to watch, as one JSON line:

```
$ hyprnux-desktop-sync --config
{"desktopSync":{"enabled":true,"targets":{...},"x11Scale":"auto","x11ScaleValue":1.0},"files":["/etc/hyprnux-shell/config.json","/etc/hyprnux/desktop-sync.json","/home/me/.config/hyprnux-shell/config.json","/home/me/.config/hyprnux/desktop-sync.json"]}
```

`files` lists the four layer files, the lowest first, the shell's user
config among them. A reader watches all four and runs `--config` again when
one changes, so a change made in the Settings page is picked up. Exit 0
with the line on stdout; exit 3 when a file that is there cannot be used,
with `hyprnux-desktop-sync: <path> cannot be used: <reason>` on stderr for
each such file and nothing on stdout; exit 2 for bad options. `--root <dir>`
reads the `/etc` files under `<dir>` instead (tests use it).

**`--apply-system`** writes the system tier for every account. It reads the
same request on stdin as the generator, and writes the files of
`render_system`'s plan (the "System plan" list in [Rules](#rules)), then runs
`dconf update` when the dconf keyfile was written or deleted:

```
# echo '{"appearance": {}, "dark": null, "palette": null, "zenProfiles": []}' \
    | hyprnux-desktop-sync --apply-system
```

- **Root only.** It refuses with exit 1 and a message when it does not run
  as root. It never asks for a password: no polkit action, no helper, no
  `pkexec`.
- **`--dry-run`** prints the plan and writes nothing; it works without root.
- **Switches from `/etc` alone**, never from a user file: layers 1, 2 and 3
  for `targets`, and layers 2 and 3 only for `enabled`. With no `enabled`
  in `/etc`, the system tier is off, like Settings' "All accounts" switch.
  Layer 2 still carries that switch until Settings writes the new file.
- **Only what is switched on.** An op goes in only when its target is
  exactly `true`.
- **Only Hyprnux's files.** A file is replaced only when it is missing or
  its first line is `MANAGED_HEADER`; `/etc/dconf/profile/user` is only ever
  created. With `enabled` off, the files Hyprnux wrote are deleted. A link, a
  special file, or a folder on the way that is a link, is not root's or is
  writable by group or others, is skipped and reported. These are the rules
  of Settings' system writer.
- **Output**: `{"dryRun": ..., "root": ..., "plan": {"enabled": ...,
  "files": [{"path", "action": "replace"|"create"|"delete"|"skip", "content",
  "reason"}], "dconfUpdate": ..., "profileWarning": ...}, "dconfUpdated": ...}`.
  Exit 1 when a file or `dconf update` failed, exit 2 for a bad request or
  bad options.
- **A broken `/etc` file refuses it**, `--dry-run` too: exit 3, the same
  line on stderr as `--config`, no plan printed and nothing written.
- **`--root <dir>`** reads and writes the `/etc` files under `<dir>`, and
  then expects the folders to belong to the owner of `<dir>`. `dconf update`
  is not run under `--root`.

**Generated files, not to edit.** These are written by the desktop sync
and overwritten at the next pass:

- for your account, the files in the [Outputs](#rules) table of "Rules"
  (`qt-style.json`, and `hyprnux.css` of GTK 3 and GTK 4), the Hyprland
  file `desktop.lua`, and the keys the shell merges into the GTK
  `settings.ini` files (the other keys there stay yours);
- for every account, the system plan's files: `/etc/gtk-3.0/settings.ini`,
  `/etc/gtk-4.0/settings.ini`, `/etc/dconf/db/local.d/50-hyprnux`, and
  `/etc/dconf/profile/user` when it was created.

Change the settings (the Settings page, or `desktop-sync.json` by hand) or
the appearance instead.

## Rules

**Input.** Each key is read on its own; a missing, `null` or wrong-typed key
takes its default without affecting the others.

| key | default | clamp |
|---|---|---|
| `fontFamily` | `DM Sans` | |
| `fontFamilyMono` | `JetBrains Mono` | |
| `fontFamilyWindowTitle` | `""` (= fontFamily) | |
| `textScale` | 1.0 | 0.9..=2.0 |
| `fontSizes.body` / `mono` / `windowTitle` | 14 / 13 / 16 | rounded, then 10..=24 / 9..=24 / 10..=32 |

These match hyprnux-ui's `FontPrefs::clamped`. `fontFamilySmall`,
`fontFamilyMenu`, `fontSizes.caption` and `fontSizes.menu` are not read: they
only fed the KDE files.

| key | default | rule |
|---|---|---|
| `iconTheme` | `Hatter` | when `dark` is true, a theme whose dark variant is its own theme (exactly `Papirus`, which becomes `Papirus-Dark`) is swapped for it; any other value, the default `Hatter` included (there is no `Hatter-Dark`), is kept as is |
| `cursorTheme` | `Hyprnux` | exactly `Hyprnux` (hyprnux-cursors), the default included, becomes `Hyprnux-White` when `dark` is true and `Hyprnux-Black` when it is false, everywhere the cursor goes, `desktop.lua` included; any other value is kept as is |
| `cursorSize` | 24 | rounded, then 16..=64 |
| `roundness` | 1.0 | 0.0..=1.5; window radius = `Radii::scaled(roundness).large`, rounded (`hyprnux-appearance`, the scale every app uses) |
| `windowControls`, `windowControlsStyle`, `windowControlsSide` | `auto`, `handle`, `center` | the GTK decoration layout (`hyprnux_appearance::appearance::gtk_decoration_layout`): `:` when `hidden` or the `none` style, else `close,maximize:` on the left (`left`) or `:maximize,close` on the right (`right`, and `center`, the handle's own). No minimize: Hyprland has none. An unknown value takes its key's default |

Theme names are sanitized like font families (below).

**Families.** A name is usable if it is non-empty, has no leading or trailing
whitespace, and contains no control character, `\`, `"`, `,`, `;`, `=` or `@`.
An unusable body or mono family falls back to its default; an unusable
window-title family falls back to the body family. Installed fonts are
not checked.

**Sizes.** The px size is the one Hyprnux apps render
(`Typography::derive`): `px = max(9, floor(size × textScale + 0.5))`. Points
are `px × 0.75`, rounded to the nearest 0.5 (ties up), and printed as `10` or
`10.5`.

**Formats.**
- Pango (GTK): `DM Sans, 10.5`. The comma stops a family ending in a style
  word ("… Medium") from being read as that style.
- GVariant: single-quoted, `\` and `'` escaped.
- Hyprland group bar: the window-title family and its px size (Hyprland takes
  logical px); `misc.font_family` is the body family.

**Op order** (stable, so a caller can diff against the last list it applied):

1. gsettings `org.gnome.desktop.interface`: `font-name`, `document-font-name`
   (body), `monospace-font-name` (mono); with `dark`: `color-scheme`
   (`prefer-dark`/`prefer-light`), `gtk-theme` (`Hyprnux-dark`/`Hyprnux`).
2. `gtk-3.0/settings.ini`, then `gtk-4.0/settings.ini`: `[Settings]`
   `gtk-font-name` (body); with `dark`: `gtk-application-prefer-dark-theme`
   (gtk-4.0: `true`/`false` with the mode; gtk-3.0: always `false`:
   GTK 3 reads it once at launch, and a dark launch with `true` stayed dark
   after the switch to light, the light theme's dark variant; `Hyprnux-dark`
   is dark by itself),
   `gtk-theme-name` (`Hyprnux-dark`/`Hyprnux`), and in `gtk-4.0` only
   `gtk-interface-color-scheme` (`dark`/`light`): GTK 4.20+ resolves
   `prefers-color-scheme` from it alone, and a GTK 4 app without libadwaita
   gets it from neither the portal nor GSettings.
3. `hypr/hyprnux/desktop.lua`, always, whatever `dark` is; with a
   `cursor = { theme, size }` block after `decoration` only when
   `hyprlandCursor` is `true`, then `motion`, then `appmenu`.
4. Icons and cursor: gsettings `icon-theme`, `cursor-theme`, `cursor-size`;
   gtk-3.0 then gtk-4.0 settings.ini `gtk-icon-theme-name`,
   `gtk-cursor-theme-name`, `gtk-cursor-theme-size`; the `data` file
   `icons/default/index.theme`; `hyprctl setcursor`.
5. Shape: gsettings `org.gnome.desktop.wm.preferences button-layout`;
   gtk-3.0 then gtk-4.0 settings.ini `gtk-decoration-layout`.
6. Colors (only when `dark` is `Some(_)`): under Reduce motion first gsettings
   `enable-animations false`, then gtk-3.0 and gtk-4.0 `settings.ini`
   `gtk-enable-animations=false`; gtk-3.0 then gtk-4.0 `hyprnux.css`;
   `qt-style.json` (`state` base); gtk-3.0 then gtk-4.0's `gtk.css` `@import`
   line.
7. Zen (only when `dark` is `Some(_)`): one `user.js` line per
   profile in [`Inputs::zen_profiles`], in that same order.
8. Terminal: `foot/foot.ini`'s
   `include=/usr/share/hyprnux/foot/hyprnux.ini` line (`config` base, `start`;
   always), whatever `dark` is and with or without Zen profiles; then,
   only when `dark` is `Some(_)`, the same file's
   `initial-color-theme=dark|light # Hyprnux: follows the light/dark switch`
   line (`config` base, `start`) and the `signal` op, `USR1` (dark) or `USR2`
   (light) to `foot`.
9. Code, always: one `jsonkey` op per Code build, in this
   order: `Code - OSS`, `Code`, `VSCodium` (`<app>/User/settings.json`,
   `config` base, `dir` `<app>/User`).
10. X11 scale, last, only with stdin's `x11Scale` and a DPI (see "Binary"):
    one `xrdb` op, `Xft.dpi`.

The `gtk-theme` ops name the Hyprnux GTK theme: the packages that apply the
ops depend on `hyprnux-gtk-theme` (the theme and its layer) and
`hyprnux-qt-style` (the Qt style).

**Qt apps.** No KDE file is generated: there is no `kdeglobals`,
`kcminputrc` or KDE color scheme. Qt apps run under
`QT_QPA_PLATFORMTHEME=gtk3`, which reads the GTK settings this crate writes
(`settings.ini` and gsettings: font, icon theme, cursor, theme name), and
the Qt style paints its palette from `qt-style.json`. On a system updated
from an earlier version, the KDE files it wrote stay where they are
(`~/.config/kdeglobals`, `~/.config/kcminputrc`,
`~/.local/share/color-schemes/Hyprnux{Dark,Light}.colors`, and from Settings
`/etc/xdg/kdeglobals` and `/etc/xdg/kcminputrc`): nothing migrates or removes
them. Only KDE apps read them; delete them by hand to drop the old colors.

**Terminal (foot).** foot reads `~/.config/foot/foot.ini`, and its
`include=` line only counts in the main section, before the first `[section]`
header, so the `terminal` op inserts the line at the `start` of the file. The
included file, `/usr/share/hyprnux/foot/hyprnux.ini`, is shipped by
`hyprnux-configs`, not by this crate. The marker is the line itself,
so a restore removes the first line containing it (the include line) and
nothing else of the user's file. `generate_from` always emits this one op,
whatever its inputs are: the on/off is the shell's per-target switch,
`desktopSync.targets.terminal` (shell store), which is `true` in skel's
`config.json` (a new account already has the line from skel) and `false` in
`default.json` (an existing account keeps its `foot.ini` untouched until it
opts in).
The shell only removes ops it applied itself (`DesktopSyncLogic.mjs`), so a
first pass never strips the line skel gave an account, and the state is never
read back from `foot.ini`.

**Terminal light/dark (foot).** `hyprnux.ini` holds foot's
`[colors-dark]` and `[colors-light]` palettes, but foot does not follow the
desktop's mode by itself: it opens its windows in `initial-color-theme`
(dark by default), and switches the open ones to its dark palette on
`SIGUSR1`, to its light one on `SIGUSR2`. So, with a `dark` answer, two more
`terminal` ops follow the include line:

- the `initial-color-theme=` line at the `start` of `foot.ini`, for the
  windows opened next. Its marker is its trailing comment,
  `# Hyprnux: follows the light/dark switch` (foot accepts a comment after a
  value), never the key: a user's own `initial-color-theme=` line is never
  taken over, and one set after ours wins for new windows;
- the `signal` op, `{"process": "foot", "signal": "USR1"|"USR2"}`, for the
  windows already open (a `foot --server` switches all of its windows). The
  shell sends it to its own account's `foot` processes only, and only when the
  mode changes (or on its first pass).

Both stay off with the rest of the target: an existing account
(`desktopSync.targets.terminal` false) sees no change.

**Values contract** (`src/values.rs`, resolved once per apply, both modes):

- Colors: `SemanticColors::for_appearance` for `accent`, `accentStrong`,
  `accentGlyphFill`, `accentContainer`, `onAccent`, the four `text*`, three
  `border*`, `hover`, `pressed`, `toggleOff`, `success`/`warning`/`danger` and
  the four `chrome*`. A wallpaper palette moves the accents only.
- Surfaces: `surfaceBase/Thin/Regular/Thick` are the glass tint at each
  tier's alpha (Frosted, or the chosen preset), `surfacePopup` the Thick tint
  at alpha 1.0. With `reduceTransparency`, `increaseContrast` or stdin
  `"glass": false` the alpha is the opaque floor instead (`glass` false in
  the file). A "Solid color" background's color steps each tier toward white
  (dark) or black (light) and its alpha replaces every tier's.
- `radii`: `Radii::scaled(roundness)`, rounded (`8/12/16` at 1.0, `4/6/8` at
  0.5). `mode` is `null` and `exceptions` is `[]` for now.
- `systemMode` (`qt-style.json` only, right after `mode`): `"dark"` or
  `"light"`, the mode of this apply's `dark` answer, always written. `mode`
  stays the user's pin and wins over it. The Qt 6 style follows Qt's own
  color scheme; the Qt 5 style, which cannot ask Qt, reads `systemMode` (a
  file without it counts as dark). `--theme-values` and `values.json` have
  no `systemMode`.
- The JSON file (`ThemeValues::to_json_string`, `hyprnux-desktop-sync
  --theme-values`) is `#RRGGBBAA` uppercase, in the contract's key order.

**Outputs.**

| File | Content |
|---|---|
| `gtk-4.0/hyprnux.css` | `:root` with `--hx-radius-*` and the light colors, then the dark colors under `@media (prefers-color-scheme: dark)`; `rgba()` |
| `gtk-3.0/hyprnux.css` | `@define-color hx_dark_<key>` then `hx_light_<key>`, snake_case; for radii other than 8/12/16, then the GTK3 theme's radius rules at those radii (`src/gtk3-radius-layer.css`, from the GTK theme's `tools/gen-radius-layer.py`) |
| `$XDG_STATE_HOME/hyprnux/qt-style.json` | the contract JSON plus `systemMode`, watched by the Qt style |

The CSS files keep this crate's `CSS_MANAGED_HEADER` as first line; the rest
is byte-identical to the reference tool (`write-values.py`, see "Vectors"). The GTK4
`gtk.css` import line also imports the layer from the `Hyprnux` theme
directory (the same file is installed into `Hyprnux-dark`, and the dark values
come from the media query, so the line never depends on the mode). Zen gets
the current mode's plain `accent`.

**System plan**, in this order, each file only when it has content:
`/etc/gtk-3.0/settings.ini`, `/etc/gtk-4.0/settings.ini`,
`/etc/dconf/db/local.d/50-hyprnux` (Replace),
then `/etc/dconf/profile/user` (CreateIfAbsent, only with the dconf keyfile).
`dconf_update` is true when the dconf keyfile is in the plan. `SYSTEM_PATHS`
lists all four. Under Reduce motion, `colors`' `gtk-enable-animations` `Ini`
ops land in the two `settings.ini` too — same "machine default" convention as
fonts/icons. `hyprnux.css`, `qt-style.json`, the `gtk.css` imports,
every `zen` op and the `terminal` lines are `Op::File`/`Op::Line`, and the
`terminal` signal an `Op::Signal`, the `code` ops `Op::JsonKey` and the
`xwayland` op an `Op::Xrdb`, per-user only, exactly like
`desktop.lua`/`icons/default/index.theme` — `render_system` ignores them.

## Vectors

`docs/desktop-sync-vectors.json` is generated by `docs/gen-vectors.py`,
written from the rules above rather than from the Rust code:

```
python3 hyprnux-desktop-sync/docs/gen-vectors.py \
    > hyprnux-desktop-sync/docs/desktop-sync-vectors.json
```

This crate's tests check `generate` against every vector. hyprnux-ui checks
the same file's `resolved` px and families against its own `FontPrefs` and
`Typography::derive`, so the two can't drift apart.

**Scope**: the vectors cover the font, theme, icon, cursor and window-shape
ops only. The color ops have their own cross-check against the reference tools:
`docs/gen-theme-vectors.py` rebuilds `docs/theme-values-vectors/<case>/`
(`default`, `pastel-accent`, `roundness-half`, `glass-off`, `solid-color`,
`reduce-motion`, `window-title`, `secondary-raised`, `secondary-glass`),
each with the request, this crate's `--theme-values` output and what the
Python tool writes from it (`write-values.py` in the GTK theme package).
`theme_value_vectors` in `src/lib.rs` asserts `values.json` byte-identical,
`qt-style.json` byte-identical to it once its `systemMode` line is put in
after `mode`, and both CSS files identical after their first line.

```
CARGO_TARGET_DIR=... python3 hyprnux-desktop-sync/docs/gen-theme-vectors.py
```

The vector test compares only the first `len(vector.ops)` ops it gets back, so
the color ops (third-party GTK/Qt colors and the Zen accent, appended after
the window-shape ops, only when `dark` isn't `null`) and the `terminal` ops
(always the very last ones) never break it.
The rest of the color ops are covered by unit tests in `crate::values`, `crate::gtk_css`,
`crate::colors` and `crate::zen`, and the `terminal` ops by `crate::terminal`
and `tests/cli.rs`.
