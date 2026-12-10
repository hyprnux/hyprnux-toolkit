---
title: "xdg-desktop-portal-hyprnux"
audience: contributor
---

# xdg-desktop-portal-hyprnux

An xdg-desktop-portal backend for the `org.freedesktop.impl.portal.Settings`
interface. It tells GTK, Qt, Electron and browser apps what Hyprnux's
appearance is, live, without them reading any Hyprnux file.

## What it publishes

Five keys in two namespaces, nothing else:

| Namespace | Key | Type | Value |
|-----------|-----|------|-------|
| `org.freedesktop.appearance` | `color-scheme` | `u` | 1 dark, 2 light (never 0) |
| `org.freedesktop.appearance` | `accent-color` | `(ddd)` | the accent (`SemanticColors.accent`), sRGB 0..1 |
| `org.freedesktop.appearance` | `contrast` | `u` | 1 when `increaseContrast` is on, else 0 |
| `org.freedesktop.appearance` | `reduced-motion` | `u` | 1 when `reduceMotion` is on, else 0 |
| `org.gnome.desktop.wm.preferences` | `button-layout` | `s` | GTK's title-bar buttons, from the window controls settings |

Object `/org/freedesktop/portal/desktop`, bus name
`org.freedesktop.impl.portal.desktop.hyprnux`, property `version` = 2.
`ReadAll(as)` takes an empty list or `""` for everything, an exact
namespace, or a prefix ending in `*`. `Read(ss)` returns a single variant of
the real type, and `org.freedesktop.portal.Error.NotFound` for any other key,
so the portal falls through to the next backend. `SettingChanged(ssv)` is
emitted only for keys whose value really changed (accent compared exactly).
The daemon exits cleanly when its bus connection closes or its name is
taken away, so it never outlives the bus it serves.

## How it resolves

Everything comes from `hyprnux-appearance/`, the crate every Hyprnux
app shares:

1. `cascade::load()`: the tolerant merge of the `appearance.json` tiers, and
   `palette::read_palette()` for the wallpaper palette.
2. `scheme::effective_scheme(&appearance, scheme::current_instant())`: the
   theme mode, the day/night schedule for `system`, the solid background's
   verdict, and the next switch instant.
3. Accent: `SemanticColors::for_appearance(..).accent`, the plain accent, not
   the contrast-adjusted fill: consumers derive their own contrast from it.
4. Button layout: `gtk_decoration_layout(..)`, the same table desktop-sync
   writes to GTK's `settings.ini`. GTK reads it live from the portal.
5. What is watched is `scheme::inputs()`.

A cascade tier that exists but is unreadable or not a JSON object, or a
`palette.json` that `read_palette()` rejects, never replaces the published
values (the cascade would silently fall back to a lower tier, and a dropped
palette would flip the accent); it is logged once per distinct cause on
stderr. On the very first start the tolerant cascade is published as it is.

### What wakes it

No polling. One `poll()` on:

- `hyprnux_appearance::file_watch::TargetsWatch` on every source file
  (`/etc/localtime` included, for a timezone change): one inotify watch on
  each file's nearest existing folder, moved down as missing folders
  appear;
- a `CLOCK_REALTIME` timerfd armed at the next day/night switch with
  `TFD_TIMER_CANCEL_ON_SET`, so a clock jump re-evaluates. Nothing is armed
  for a fixed theme.

`scheme::DAYNIGHT_NOW_ENV` (`HYPRNUX_DAYNIGHT_NOW`, QA only) freezes the clock
at an ISO-8601 UTC instant, like hyprnux-ui, and no timer is armed.

On every wake the daemon keeps the last good files: a broken file is logged
once and ignored, and the clock is still re-evaluated against the last good
ones, so a day/night switch is never missed.

## Install layout

| File | Installed at |
|------|--------------|
| daemon | `/usr/lib/xdg-desktop-portal-hyprnux` (libexec-style, like xdg-desktop-portal-gtk) |
| `data/hyprnux.portal` | `/usr/share/xdg-desktop-portal/portals/hyprnux.portal` |
| `data/org.freedesktop.impl.portal.desktop.hyprnux.service` | `/usr/share/dbus-1/services/` |
| `data/xdg-desktop-portal-hyprnux.service` | `/usr/lib/systemd/user/` (activated on demand, no `WantedBy`) |
| screen-cast relay daemon | `/usr/lib/xdg-desktop-portal-hyprnux-screencast` |
| `data/org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast.service` | `/usr/share/dbus-1/services/` |
| `data/xdg-desktop-portal-hyprnux-screencast.service` | `/usr/lib/systemd/user/` (activated on demand, no `WantedBy`) |
| `data/hyprnux-screencast.portal` | `/usr/share/xdg-desktop-portal/portals/hyprnux-screencast.portal` |
| picker launcher | `/usr/lib/hyprnux/hyprnux-screencast-picker` |
| a link made at install, to the launcher | `/usr/lib/hyprnux/xdph-path/hyprland-share-picker` (`-> ../hyprnux-screencast-picker`) |
| `data/hyprnux-picker.conf` | `/usr/lib/systemd/user/xdg-desktop-portal-hyprland.service.d/hyprnux-picker.conf` |

## Routing

This package ships no `portals.conf`, and `hyprnux.portal` has no `UseIn=`
(deprecated): routing is explicit in `portals.conf`, owned by hyprnux-os.
Making Settings go to us first, `org.freedesktop.impl.portal.Settings=hyprnux;gtk`,
belongs there.
Note that in xdg-desktop-portal 1.22 the `portals.conf` files of every
directory stack (`~/.config`, `$XDG_CONFIG_DIRS`, `/etc/xdg`, `$XDG_DATA_HOME`,
`/usr/share`), so a user-level file that lists `gtk` first puts gtk ahead of us.
With several backends, `Read` takes the first that succeeds, `ReadAll` merges
per key with the first-listed backend winning, and every backend's
`SettingChanged` is re-emitted as it is.

## ScreenCast relay

A second daemon, `xdg-desktop-portal-hyprnux-screencast`, relays
`org.freedesktop.impl.portal.ScreenCast` to the real backend (xdph). It replays
the choice the user made a few seconds ago, so the picker does not show twice
for one share, and it remembers what an app was last shared with (a monitor's
name, a window class, no restore data, no token) so a picker can preselect it.
It never skips the picker for an app whose identity anyone can forge: a host
app is asked again after those few seconds, "remember" or not, and no app is
ever handed a restore token (one that an app brings is dropped). Its own
interface is served only to the shell, the Settings app and our picker
launcher; a picker of ours reads the requests in progress from it and says what
the user ticked for "remember" with `Answer` (without an answer, the backend's
own rule applies). The launcher, `hyprnux-screencast-picker`, is the program
xdph would run in place of its own picker: it hands the choice to the shell
over a socket and falls back to xdph's picker whenever the shell cannot take
part. At its first start the relay also empties the restore tokens the portal
frontend stored earlier. It is not routed to: a `.portal` file ships, but
nothing calls the relay until `portals.conf` names it. The launcher, on the
other hand, is what xdph runs once it has started again after the install: a
drop-in of xdph's user service puts a private folder holding one link to it
first in xdph's `PATH` (nothing is written in the user's folder), and the
launcher falls back to xdph's own picker whenever the shell cannot take part.
What it keeps, where, who can reach it, the options not taken and how to wire
it in: [docs/screencast-relay.md](docs/screencast-relay.md).

## Testing

```bash
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

`tests/private_bus.rs` starts its own `dbus-daemon` (abstract socket, no
service activation), runs the built daemon on it with throwaway
config/state/data directories and a frozen clock, and never touches the
session bus. It needs `dbus-daemon` installed. To run the daemon by hand, do
it under `dbus-run-session`, never on your live session bus.

`tests/screencast_relay.rs` does the same for the relay, between a fake portal
frontend and a fake backend, with its own state and data folders. It needs a
debug build (the default of `cargo test`): the relay's control interface only
serves a closed list of programs, and a debug build alone reads more from an
environment variable so the test program and the picker launcher can call it.
The same file runs the launcher against a fake shell on a socket and a fake
original picker, both set by debug-build-only environment variables.
