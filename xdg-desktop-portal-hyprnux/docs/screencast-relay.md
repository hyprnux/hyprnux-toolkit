---
title: "ScreenCast relay"
audience: contributor
---

# ScreenCast relay

`xdg-desktop-portal-hyprnux-screencast` sits between the portal frontend and
the real ScreenCast backend (xdph, `org.freedesktop.impl.portal.desktop.hyprland`).
It forwards every call and, in two cases, answers a question the user already
answered, so the picker is not shown again.

**Nothing activates it.** This package ships the binary, a D-Bus service file
and a systemd user unit for it, but no `.portal` file and no `portals.conf`.
The portal frontend never calls it until the routing names it (see
[Hook-up](#hook-up)).

## What goes over the bus

| | |
|--|--|
| Bus name | `org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast` |
| Object | `/org/freedesktop/portal/desktop` |
| Interface | `org.freedesktop.impl.portal.ScreenCast`, impl version 6 (never advertised higher) |
| Methods | `CreateSession(oosa{sv})`, `SelectSources(oosa{sv})`, `Start(oossa{sv})`, each `-> (ua{sv})` |
| Properties | `AvailableSourceTypes`, `AvailableCursorModes`, `version`, read from xdph at each read |

The frontend (`org.freedesktop.portal.Desktop`) is the only caller served;
anyone else gets `AccessDenied`. Each call carries a `handle` (Request) and
the session calls a `session_handle` (Session), both under
`/org/freedesktop/portal/desktop/{request,session}/`. The relay:

- exports a `org.freedesktop.impl.portal.Request` at the `handle` while the
  call is in flight; its `Close` is forwarded to xdph;
- exports a `org.freedesktop.impl.portal.Session` (`Close`, signal `Closed`,
  property `version` = 1) at the `session_handle` once `CreateSession`
  succeeded. The frontend's `Close` is forwarded to xdph; xdph's own `Closed`
  (taken only from the current owner of xdph's name) is re-emitted from the
  relay's object. Only the connection that created a session or request may
  close it;
- calls xdph with the same paths and arguments (a different peer, so the
  paths do not clash) and returns its answer, errors included: the error name
  and message are passed through unchanged.

The video does not pass through the relay or the backend: `Start` returns
PipeWire node ids, and the app opens them itself.

## Decisions

All in `src/screencast/decision.rs`, pure, no D-Bus, tested as a table.

| Situation | Result |
|-----------|--------|
| empty `app_id`, or one that is not a plain desktop file id (`[A-Za-z0-9._+-]`, 255 bytes at most, no leading dot) | never replayed, never learned |
| the app sends `restore_data` itself | forwarded untouched, nothing learned |
| `types` or `multiple` differ from the question the choice answered, or are malformed | the picker shows |
| a same-app session opens less than 5 s after the user's choice | (a) the choice is replayed to xdph, its restore data in `SelectSources`, `persist_mode` 2 |
| xdph returned `restore_data` with `persist_mode` 2 (the user asked to remember) | (b) kept for that app, replayed until revoked |
| xdph refuses or the user cancels a replayed `Start` | the app's entries are erased, the picker shows next time |
| the user cancels a fresh choice | never memorized |
| xdph does not answer (gone, no reply) | the error is returned as it is, nothing is memorized, nothing is erased |

Only one stream of one known source type that was among the types asked is
ever kept. A replay never promises the app more persistence than the app asked:
without `persist_mode` the restore data and persist mode are removed from the
answer.

### The bound of (a)

5 seconds (`GESTURE_WINDOW`), counted on the monotonic clock from the user's
choice. A replay does not extend it and an open session does not either. The
`app_id` is the browser, not the site: a share that stays open for an hour
must not let another tab in without a question. Chrome and Electron open two
or three sessions within a second of one share, which is what the window is
for. There is no timer: the age is compared when a request arrives.

Limits that matter:

- xdph returns `restore_data` only when the picker's remember flag is set,
  and then with `persist_mode` 2. So with the stock xdph picker (a) is not
  reached on its own: a choice without "remember" leaves nothing to replay.
  (a) works as soon as the backend hands back restore data with another mode
  (the tests use a fake backend that does).
- Sessions of one app that start before the first one's `Start` completed are
  not serialized: each of them shows the picker.

## What is retained, and where

`$XDG_STATE_HOME/hyprnux/screencast-relay.json` (usually
`~/.local/state/hyprnux/`), format version 1, written only for (b):

```
app_id, asked_types, asked_multiple, target_type, target_name (readable),
saved_at, provider, provider_version, data (the backend's opaque restore
payload, hex)
```

No image, no window content, no PipeWire id. The (a) memory lives in the
relay's process only and is never written. The relay logs on stderr (the
user's journal) each replay, with its source and the app id, and each file it
does not read or cannot write.

- The folder is created `0700`, the file `0600`, written to a temporary file
  next to it, synced, and renamed over the old one.
- The file is read only at start, and only when the folder and the file are
  owned by this user, are not links, the file is not group- or
  other-accessible and the folder is not group- or other-writable. Anything
  else (damaged, too big, another version, a bad entry) means nothing, or
  only that entry, is remembered; the relay never fails on it.
- Bounds: 64 apps (the newest win), 256 KiB for the file, 1 KiB of restore
  payload, 64 bytes for the provider name, 128 for the target name, 255 for
  the app id.

## Who can read or write

- The file: every process of this user. The mode keeps other users out; it
  does nothing against the user's own processes.
- The relay's own interface, on the same bus name and object,
  `org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay`: any process
  of the session on the bus. It cannot hand out a capture, a token or restore
  data; it can only list and forget.

| Method | Returns |
|--------|---------|
| `PendingRequests()` | `a(sssb)`: `app_id`, readable name (the app's `.desktop` `Name`, else the id), icon name (`Icon`, else empty), whether remembering is allowed for that id |
| `RememberedApps()` | `a(sssusx)`: `app_id`, name, icon, source type, target name, saved at (unix seconds) |
| `Revoke(s)` | `b`: whether there was a remembered choice; also forgets the same-gesture memory |
| `RevokeAll()` | `u`: how many remembered choices went |
| property `version` | `u` = 1 |

## What a hostile process of the session gains

Compared with what it can already do as the same user:

- Reading the file: nothing it cannot read already, and it holds no image;
  the restore data only means something to xdph on a request that the portal
  frontend vouches for with an app id.
- Writing the file or forging a remembered entry: the relay reads the file
  only at start, so this needs a restart to take effect, and then only lets
  that app id obtain the named target without a question. A process that
  can do so can already use the compositor's own screen-capture protocols.
- Calling `Revoke` or `RevokeAll`: makes the picker show again. This is a
  nuisance, not a gain.
- Claiming an app id: the frontend derives the host `app_id` from the
  caller's systemd unit name (`app-...scope`) and says itself that there is no
  security guarantee for host apps; a process that runs under a unit name of
  its choosing, or a child of the app, inherits the id and with it the
  remembered choice. This is the one real change the relay makes: it widens a
  host app's id from "labels the picker" to "can skip the picker". It is
  only as strong as the id. Sandboxed (Flatpak) apps get a verified id.
- Calling the relay's ScreenCast methods directly: refused (not the
  frontend).

Apps launched from our dock, launcher, bar or notifications get a
non-empty `app_id` when a desktop file of that id exists: the shell's launcher
helper starts them in `app-hyprnux-<id>-<random>.scope`
(`packages/hyprnux-launcher-helper/src/launch.rs`). Apps started by a
compositor `exec`, a keybind or a terminal do not run in an `app-` unit of
their own and have an empty id: they get the picker every time.

## Revocation

`Revoke(app_id)`, `RevokeAll()`, or delete the file and restart the relay.
Editing the file while the relay runs has no effect, and the relay's next
write replaces it. Revoking does not touch the portal's own permission store
(the `restore_token` side), which is the frontend's.

## Hook-up

What it takes to put the relay in the path, none of it done here:

1. A portal file, for example `hyprnux-screencast.portal`:

   ```
   [portal]
   DBusName=org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast
   Interfaces=org.freedesktop.impl.portal.ScreenCast;
   ```

   It is not shipped: whether declaring the interface alone would route calls
   to the relay is not documented, so the routing is left to `portals.conf`
   only.
2. In `hyprland-portals.conf` (hyprnux-os):
   `org.freedesktop.impl.portal.ScreenCast=hyprnux-screencast;hyprland`.
3. Install the daemon at `/usr/lib/xdg-desktop-portal-hyprnux-screencast`,
   the `.service` file in `/usr/share/dbus-1/services/` and the unit in
   `/usr/lib/systemd/user/`. xdph keeps its own `.portal` and is started by
   D-Bus activation when the relay first calls it.
4. A picker of ours, if there is one, would call `PendingRequests` to show
   who is asking, and `RememberedApps`/`Revoke` from a settings page.

## Not covered

- Nothing ran against the real portal frontend or the real xdph; the tests
  use a fake frontend and a fake backend on a private bus, which keep only
  the contract of the interface description.
- How xdph answers a replay with `persist_mode` 0, whether it rotates the
  restore data on a replay, and whether its `Closed` is a broadcast (the
  relay only listens to broadcasts).
- Whether the frontend falls back to the next backend when the relay is
  down; list `hyprland` after it and check on a live session.
- Concurrent sessions that start before a choice completes (see above).
- The `app_id` itself: the relay trusts the frontend's value.
