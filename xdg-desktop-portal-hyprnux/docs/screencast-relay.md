---
title: "ScreenCast relay"
audience: contributor
---

# ScreenCast relay

`xdg-desktop-portal-hyprnux-screencast` sits between the portal frontend and
the real ScreenCast backend (xdph, `org.freedesktop.impl.portal.desktop.hyprland`).
It forwards every call. In one case it answers a question the user answered a
moment ago, so the picker does not show twice for one share. It also keeps what
an app was last shared with, as a preference a picker can preselect: never as a
permission.

The principle behind every choice below: **a name an app can forge must never
make the consent disappear.** The picker is the consent. A host app's
`app_id` is a string anyone can pick (see [Identity](#identity)), so it is
never enough to skip the picker, except for the few seconds of one gesture.

One rule follows, without exception: **the relay never hands an app a restore
token.** A `Start` answer carries no `restore_data` and `persist_mode` 0,
whatever the app asked for and whatever the user chose; "remember" keeps a
preference for the picker and nothing else. An app that asks for persistence
itself (OBS, `persist_mode` 1 or 2) sees the picker at each new session outside
the same gesture, with its last choice preselected (see
[Decisions](#decisions)).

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
  and message are passed through unchanged. The one rule on the content is that
  no restore token goes to an app: a `Start` answer carries no `restore_data`
  and `persist_mode` 0, the answers to `CreateSession` and `SelectSources`
  carry neither, and a `restore_data` an app brings in `SelectSources` is
  dropped before xdph sees it (see [Decisions](#decisions));
- forgets what a frontend held when that frontend goes away (see [When the
  frontend goes away](#when-the-frontend-goes-away)).

The video does not pass through the relay or the backend: `Start` returns
PipeWire node ids, and the app opens them itself.

## Identity

What a backend is told, in xdg-desktop-portal 1.22.1 (`src/screen-cast.c`): the
request handle, the session handle, the app id string
(`xdp_app_info_get_id`) and the options. The options of `SelectSources` are
reduced to `types`, `multiple`, `cursor_mode`, `restore_token` (turned into
`restore_data`) and `persist_mode`; those of `Start` are empty. **No flag says
whether the caller is sandboxed**, so the relay cannot tell a verified id
from a claimed one.

- A Flatpak app's id is read from its `/.flatpak-info` by the frontend. It
  cannot be chosen by the app.
- A host app's id comes from `get_app_from_pid()` in
  `src/xdp-app-info-host.c`: the name of the caller's systemd unit when it
  starts with `app-` and an `<id>.desktop` exists. The same file says, in
  `maybe_get_pidfd_from_pid()`, "There are no security guarantees for host
  apps". A process can run under a unit name of its choosing, and the children
  of an app inherit its unit.

Apps launched from our dock, launcher, bar or notifications get a non-empty
`app_id` when a desktop file of that id exists: the shell's launcher helper
starts them in `app-hyprnux-<id>-<random>.scope`
(`packages/hyprnux-launcher-helper/src/launch.rs`). Apps started by a
compositor `exec`, a keybind or a terminal do not run in an `app-` unit of
their own and have an empty id.

## Decisions

All in `src/screencast/decision.rs`, pure, no D-Bus, tested as a table. There
are two memories, both keyed by the app id the frontend gives:

- **the same gesture**, in the relay's memory only, for 5 seconds;
- **the preference**, on disk: what the user chose last time with "remember"
  on. It holds no restore data. It is handed to a picker for preselection and
  never replayed.

| Situation | Result |
|-----------|--------|
| empty `app_id`, or one that is not a plain desktop file id (`[A-Za-z0-9._+-]`, 255 bytes at most, no leading dot) | the picker shows; nothing is replayed or learned |
| `types` or `multiple` differ from the question the last choice answered, or are malformed | the picker shows |
| a same-app session opens less than 5 s after the user's choice, same question | the choice is replayed to xdph from memory (its restore data in `SelectSources`, `persist_mode` 2): no picker. The data goes to xdph only, never to the app |
| any other request of a host app (after 5 s, after a restart, any other time) | the picker shows, whatever the preference says |
| the user chose in xdph's own picker (no `Answer`), with "remember" on (restore data with `persist_mode` 2 in the `Start` answer) | the preference is written (kind, output or window class, readable name, date) |
| the same, with "remember" off (no restore data, or a lower mode) | the preference is erased |
| the user chose in a picker of ours that called `Answer(request, remember)` | the answer decides: `true` writes the preference when the `Start` succeeds, `false` erases it. The restore data the backend returns serves the same gesture only (memory, 5 s) and says nothing about "remember" |
| the `Start` is cancelled, refused or gets no answer after an `Answer` | the answer is dropped: nothing is written, nothing is erased |
| xdph refuses or the user cancels a replayed `Start` | the same-gesture memory is erased; the preference stays |
| the user cancels a fresh choice, or xdph refuses it | nothing is learned, nothing is erased |
| xdph does not answer (gone, no reply) | the error is returned as it is, nothing is learned, nothing is erased |

Whatever the row, an app is never handed a restore token (next section).
Only one stream of one known source type that was among the types asked is
ever remembered.

### No restore token for an app

A `Start` answer carries no `restore_data` and `persist_mode` 0, whatever the
app asked (`persist_mode` 1 or 2), whatever the user chose ("remember" on or
off) and whether or not an `Answer` was given. "Remember: yes" writes the
preference and nothing else. Going the other way, a `restore_data` the app
brings in `SelectSources` (an old token held by the frontend's permission
store, from before the relay or from another backend) is dropped before xdph
sees it: the request goes on as if the app had brought none, so the picker
shows, or the request is the same gesture's replay, from the relay's own data.
An empty or malformed `app_id` stays "the picker, nothing learned, nothing
replayed", the app's data dropped as well.

The same strip applies to the answers to `CreateSession` and `SelectSources`:
no `restore_data` and no `persist_mode` in either, whatever the backend put
there (xdph puts nothing of the sort in them, but the frontend would store
what it finds for the app all the same, so the relay does not rely on the
backend). Their other keys come through unchanged, and a `Start` answer is
the only one that says `persist_mode` 0.

Why: the frontend stores the token a `Start` answer carries in its permission
store, under the same app id, and xdph restores a source without a picker for
whoever presents it. The app id of a host app is forgeable, so a token handed
to an app is a consent that any process under that name could use later. The
relay reads the raw answer before it strips it: the restore data feeds the same
gesture, to xdph only (see [How the picker says
"remember"](#how-the-picker-says-remember) for why our picker always produces
it).

The cost, taken knowingly: an app that asks for persistence itself (OBS) sees
the picker at each new session outside the same gesture, with its last choice
preselected. One key press confirms it. The portal's standard behavior elsewhere
is the opposite, see [Options not taken](#options-not-taken).

### The bound of the same gesture

5 seconds (`GESTURE_WINDOW`), counted on the monotonic clock from the user's
choice: the moment the backend granted the session's `SelectSources` (where
xdph shows its picker), kept on the session and handed to what the `Start`
learns. It is not counted from the end of `Start`, which a slow or held call
may delay by seconds: a slow `Start` does not give the choice more time. A
`Start` with no granted `SelectSources` before it has no choice to count from,
so it keeps no gesture at all. A replay does not extend the window and an open
session does not either. The
`app_id` is the browser, not the site: a share that stays open for an hour
must not let another tab in without a question. Chrome and Electron open two
or three sessions within a second of one share, which is what the window is
for. There is no timer: the age is compared when a request arrives.

Can the relay ask xdph for restore data on its own, to replay the gesture even
when the user did not tick "remember"? No. In xdph v1.5.0
(`src/portals/Screencopy.cpp`) `onSelectSources` reads `restore_data` and
`persist_mode`, but `persist_mode` is only stored and logged, never consulted
again. `onStart` adds `restore_data` and `persist_mode` 2 to its answer only
if the session's `allowToken` is set, and `parsePickerSelection`
(`src/shared/ScreencopyShared.cpp`) sets it when the picker prints the flag
`r`, or `onSelectSources` when it was given valid restore data. So whether
restore data exists is the picker's "remember" flag and nothing the relay can
request. The consequence stays: the same-gesture replay only works when xdph
handed back restore data, that is when the user ticked "remember" (or xdph's
configuration turns the flag on by default). Without it, nothing is replayed
and each of an app's sessions shows the picker.

Sessions of one app that start before the first one's `Start` completed are
not serialized: each of them shows the picker.

## What is retained, and where

`$XDG_STATE_HOME/hyprnux/screencast-relay.json` (usually
`~/.local/state/hyprnux/`), format version 2, written only for a choice made
with "remember" on:

```
app_id, target_type (1 monitor, 2 window), target_output (a monitor's name),
target_class (a window's class), target_name (readable), saved_at
```

That is all the disk holds. **No restore data, no token, no window handle, no
window title, no image, no PipeWire id.** xdph's restore payload carries no
window title (its keys are `output`, `geometry`, `workspace`, `windowHandle`,
`windowClass`, `timeIssued`, `token`, `withCursor`), so a window is
preselected by class. A file of the first format (which kept restore data) is
read as nothing and is replaced by the next write. The same-gesture memory,
with its restore data, lives in the relay's process only, for 5 seconds, and is
never written or handed to anyone.

The relay logs on stderr (the user's journal) each replay and each file it
does not read or cannot write. A replay line does not name the app; set
`HYPRNUX_SCREENCAST_DEBUG=1` in the relay's environment to add the app id (and
the program of a refused control call).

- The folder is created `0700`, the file `0600`, written to a temporary file
  next to it, synced, and renamed over the old one.
- The file is read only at start, and only when the folder and the file are
  owned by this user, are not links, the file is not group- or
  other-accessible and the folder is not group- or other-writable. Anything
  else (damaged, too big, another version, a bad entry) means nothing, or
  only that entry, is remembered; the relay never fails on it.
- Bounds: 64 apps (the newest win), 256 KiB for the file, 128 bytes for each
  of the output, the class and the name, 255 for the app id.

## The relay's own interface

`org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay`, on the same bus
name and object, for a picker and a settings page:

| Method | Returns |
|--------|---------|
| `PendingRequests()` | `a(sssbusssxs)`, one row per request in progress, the oldest first: `app_id` (cleaned, see below), readable name (the app's `.desktop` `Name`, else the id), icon name (`Icon`, else empty), whether a preference may be kept for that id, then the preference the relay holds for that app: kind (`0` and empty texts when none), output, window class, readable name, date (unix seconds), and last the request's id |
| `Answer(sb)` | `()`: `request` (an id from `PendingRequests`), `remember` (what the user chose in the picker). Accepted for a request still in progress and listed, once |
| `RememberedApps()` | `a(sssusssx)`: `app_id` (cleaned, see below), name, icon, kind, output, window class, readable name, saved at (unix seconds) |
| `Revoke(s)` | `b`: whether there was a preference; also forgets the same-gesture memory |
| `RevokeAll()` | `u`: how many preferences went |
| property `version` | `u` = 2 (1 had neither the request id nor `Answer`) |

No reply carries restore data or a token: the relay does not keep any on disk
and never hands out the one in memory.

**The app id is cleaned** before it is shown, like every other text these
replies carry: control characters removed, at most 255 bytes, cut on a
character boundary. The id comes from the calling app's unit name through the
frontend and is whatever its caller made it, and a picker draws it. When the
app has no desktop file the readable name is that cleaned id. The cleaning
changes nothing about what the relay decides: whether a preference may be kept
(`remember_allowed`), which preference is shown and which desktop file is looked
up all use the id as it came, so an id that is not a plain one finds nothing,
whatever it looks like once cleaned.

**The request id** is the relay's own opaque name for a request (`req-<n>` from
a counter that starts at 1 and never repeats over the life of the process). It
is not the bus path of the request's handle, which the relay never gives out.
A client must treat it as opaque. It is not a secret: what keeps another
program from answering is the [caller check](#who-may-call-it), not the id.

**`Answer(request, remember)`** is what the user chose for "remember" in a
picker of ours. Rules:

- an unknown or finished request, an id that is not one of the relay's
  (including the path of a handle): `org.freedesktop.DBus.Error.InvalidArgs`,
  `no such request`;
- a request already answered, or another call of a session that already has an
  answer: `org.freedesktop.DBus.Error.Failed`, `this request was already
  answered`. The first answer of an exchange stands and no other replaces it.
  Both leave everything as it was;
- an answer is kept for the `Start` that ends the exchange. It is dropped when
  the `SelectSources` it was given in is cancelled or fails, when a new
  `SelectSources` starts, and when the `Start` is cancelled, refused or gets no
  answer (nothing is then written or erased). It is never written to disk;
- an app id the relay never keeps a preference for (`remember_allowed` false)
  may be answered; the answer keeps nothing for it.

### Who may call it

Not every process of the session. For each call the relay asks the bus for the
credentials of the caller's connection (`GetConnectionCredentials`: user id and
process id) and serves it only if the user id is the relay's own **and**
`/proc/<pid>/exe` is one of a closed list of constants
(`src/screencast/caller.rs`):

| Program | Why |
|---------|-----|
| `/usr/bin/quickshell` | the shell (`hyprnux-shell.service`) |
| `/usr/bin/hyprnux-settings` | the Settings app |
| `/usr/lib/hyprnux/hyprnux-screencast-picker` | the launcher of our picker (nothing installs it yet; this is its place) |

The launcher must be a compiled executable. A script would show as its
interpreter in `/proc/<pid>/exe` (`/usr/bin/bash`, `/usr/bin/python3`), which
is not on the list and which no one should add.

**After a system update.** When the package that owns a program is updated
while the program runs (the shell and the Settings app run for the whole
session), the kernel reports the path of its old, replaced file with a
` (deleted)` suffix: `/usr/bin/quickshell (deleted)`. Refusing that would shut
the shell out of the interface after every update until it restarts, so exactly
one ` (deleted)` suffix, with its space, is removed before the comparison with
the list. Still refused: two suffixes, a path that is not on the list (with or
without the suffix), the suffix anywhere but at the end, and any variant of its
spelling.

The cost, taken knowingly: a file really named `… (deleted)` in the same folder
would pass for the program it is named after. No such file can exist in
`/usr/bin` or `/usr/lib/hyprnux`, where only root writes, which is why the
suffix is accepted at all. A process in a mount namespace of its own could put
a program under the plain listed path just as well, so the suffix gives it
nothing it did not have.

Anyone else gets `AccessDenied`, whatever they ask. Debug builds (never release
builds: the code is compiled out) read one more path from
`HYPRNUX_SCREENCAST_TEST_CALLER_EXE`, so the test program can call; the test
suite needs a debug build for that reason.

What this is worth, honestly: **a reduction of surface, not a security
boundary.** A process of the same user can start `quickshell` with a
configuration of its own (it runs whatever QML it is given) or inject code
into a running one, and then it passes. Credentials are read when the call
arrives; a process id can be reused, and a process can `exec` a listed program
after connecting. The check keeps out the ordinary case: a script, a helper of
a browser extension, a compromised app that merely finds the bus name and
calls it.

What an attacker who gets through gains at worst: the list of apps and what
they were last shared with (a monitor name or a window class), the ability to
make the picker show again (`Revoke`), and the ability to see which app is
being asked right now. A preselection the picker displays is a hint the user
still has to validate: nothing in the relay turns a preference into a capture.
Nothing it returns is a token.

`Answer` adds one thing: a false `remember: true`, sent before the picker
returns, makes the relay write a preference the user did not ask for. That is
a hint for the picker (a source, for an app id) and nothing more. No app gets a
restore token whatever the relay is told (see [No restore token for an
app](#no-restore-token-for-an-app)), so a false answer cannot let any app skip
a picker. A false `remember: false` erases a preference, the same nuisance as
`Revoke`. Both need a caller that passes the check above.

## What a hostile process of the session gains

Compared with what it can already do as the same user:

- Reading the file: the apps and the monitor names or window classes they
  were last shared with. No restore data, no token, no image.
- Writing the file or forging a preference: the relay reads the file only at
  start, and a preference only ever preselects an entry in a picker the user
  confirms. It cannot skip the picker.
- Calling `Revoke` or `RevokeAll`: makes the preselection go away. A nuisance,
  not a gain. This is limited by the [caller check](#who-may-call-it).
- Claiming an app id: a process that runs under a unit name of its choosing, or
  a child of an app, inherits that id. With this relay that earns it a
  preselection at most, and a request within 5 seconds of the same app's
  choice: the same gesture, for the same question, for what the user just
  picked. It does not earn the picker's absence at any other time, and no
  token to present later.
- Calling the relay's ScreenCast methods directly: refused (not the
  frontend).

## When the frontend goes away

A session belongs to the frontend connection that created it: only that
connection may close it, start it or answer for it. When the frontend exits,
crashes or is restarted, a new connection takes its place and can do none of
that for the old sessions, which would pile up (256 at most) and leave a
picker up that nobody can answer. So the relay listens to the bus daemon's
`NameOwnerChanged` (only the daemon's own signals count: the sender is checked)
and, when a frontend connection is gone, in one step:

- forgets its sessions and takes their objects off the bus;
- forgets the requests in progress for them (a picker no longer lists them);
- forgets the same-gesture memory of the apps of those sessions (a preference
  stays: it is the user's, not the frontend's);
- tells xdph, one best-effort call after the other from a thread of its own,
  to close the requests (a picker xdph shows may then go away) and the sessions
  (a capture that nobody can stop any more ends). A backend that does not answer
  changes nothing here.

"Gone" is: a connection whose own unique name lost its owner (it closed), or the
frontend's well-known name (`org.freedesktop.portal.Desktop`) leaving its owner,
whether it became free or another connection took it. The connection that held
the name is the one whose sessions go. Any other name changing owner is none of
the relay's business, and a connection that held nothing of ours changes
nothing. A gesture is not tied to a connection; only those of the apps of the
sessions that went are forgotten, so a gesture whose session had already ended
lives out its 5 seconds.

## Revocation

`Revoke(app_id)`, `RevokeAll()`, or delete the file and restart the relay.
Editing the file while the relay runs has no effect, and the relay's next
write replaces it. **Revoking does not clear the portal frontend's own
permission store** (the `restore_token` side, held by xdg-desktop-portal in its
permission store), which is the frontend's. The relay adds no token to it (it
hands none to any app), and a token already there is no use through the
relay: the app presents it in `SelectSources` and the relay drops it. A token
presented to xdph without the relay in the path is still restored by xdph.

## How the picker says "remember"

There are two cases, and `finish_start` tells them apart by whether the
exchange got an `Answer`.

**xdph's own picker (no `Answer`).** The relay learns "remember" from the
backend: xdph (v1.5.0) puts `restore_data` with `persist_mode` 2 in the `Start`
answer only when the picker printed the remember flag `r`.

- restore data with mode 2 in the answer: "remember" is on, the preference is
  written;
- no restore data, or a lower mode: it is off, the preference is erased;
- a cancel, a refusal or no answer: nothing changes.

The stock xdph picker does not ask the relay and preselects nothing.

**A picker of ours (`Answer`).** It always prints the flag `r`. xdph returns
restore data only then, and the same-gesture replay needs it (Chrome and
Electron open two or three sessions for one share, and the user ticked nothing
for the second and third). So restore data in the answer no longer means the
user wants to be remembered, and the picker says it explicitly. The whole flow:

1. xdph runs our picker for a `SelectSources`. The relay has already listed
   the request.
2. The picker calls `PendingRequests()`, finds the request, reads the
   preference of the asking app and preselects it (kind 1, the output; kind 2,
   the window class). It always lets the user choose. The rows are oldest
   first. A replayed request is never listed (it shows no picker). When several
   requests are in progress the relay cannot tell from the list which one xdph
   asked the picker about (a `Start` in progress is listed too, though xdph
   shows no picker for it), so the picker has to pick the row it serves.
3. The user chooses and ticks, or not, "remember" (the picker's own box).
4. **Before printing anything**, the picker calls
   `Answer(request, remember)`. Once the picker prints its selection xdph
   answers the `SelectSources`, the request is over and an `Answer` would be
   refused.
5. The picker prints `[SELECTION]r/…`: the flag `r` whatever the box said,
   then the rest of the line as xdph's picker protocol defines it.
6. The relay reaches `Start`: `remember = true` writes the preference (the
   chosen source, kind and output or class) when the `Start` succeeds;
   `remember = false` erases the preference. The restore data xdph returns is
   kept in memory for the same gesture, 5 seconds, towards xdph only, and is
   never read as "remember". The `Start` answer to the app carries no restore
   token in either case.

If the user cancels, the picker calls nothing; whatever follows (a `Start`
that is cancelled or fails) teaches nothing, and an `Answer` already given is
dropped with it. If the exchange got no `Answer` (a picker that does not call
it, or xdph's own), step 6 is the first case above. An app that brought
restore data itself is a request like any other (the data is dropped, the
picker shows) and its `Answer` works as usual.

## Options not taken

- **Silent replay for a host app, on a stored "remember".** Rejected: the app
  id is forgeable (see [Identity](#identity)), so any process able to name
  itself like a remembered app would get the capture without a question. The
  relay keeps a preference instead and the picker always shows.
- **Keeping restore data on disk for apps with a verified identity (Flatpak).**
  Not taken: the backend only receives the app id string, no sandbox flag, and
  no way to re-derive one from the handle path or the bus credentials was
  proven without a real Flatpak. Restore data is therefore not stored at all,
  for any app. If a verified-identity signal reaches the backend one day, this
  is the place to reopen.
- **The relay asking xdph for persistence by itself.** Not possible (see [the
  bound of the same gesture](#the-bound-of-the-same-gesture)): xdph ignores
  `persist_mode`.
- **The control interface open to the whole session.** Rejected: any process
  on the bus could list the apps and what they share, and revoke them. The
  caller check is a reduction of surface (see [Who may call
  it](#who-may-call-it)), and what the interface does is small on purpose.
- **A window title in the preference.** xdph's restore payload does not carry
  one; the class is what exists.
- **Reading "remember" from the restore data when our picker answers.**
  Rejected: our picker always asks xdph for restore data (the same-gesture
  replay needs it), so its presence says nothing about the user's wish. A
  preference written from it would remember every choice.
- **Letting a later `Answer` replace the first**, or an `Answer` keyed by the
  app id or by the bus path of the request's handle. Rejected: the first answer
  of an exchange stands, and the request's own id is a name the relay made up,
  so that no program holding only an app id or a path can answer for a request.
- **A random request id.** Not needed: the id is no secret, the caller check
  is what decides who may answer, and a counter is enough to name a request
  once over the life of the process.
- **Handing the portal's standard token to the apps that ask for persistence,
  when the user ticks "remember".** This is what the portal does elsewhere, and
  what OBS expects (`persist_mode` 1 or 2, then a token to present at the next
  launch). Not taken: the frontend would store that token under the app id,
  which is forgeable, and xdph restores a source without a picker for whoever
  presents it, so a forged name would make the consent disappear. The cost,
  taken on purpose: those apps see the picker at each launch (outside the same
  gesture), with the last choice preselected, and one key press confirms it.
- **Forwarding the restore data an app brings in `SelectSources`.** Not taken
  for the same reason: an old token from the frontend's store would be restored
  by xdph with no picker. It is dropped, and the picker shows.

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
4. A picker of ours, if there is one, installed as
   `/usr/lib/hyprnux/hyprnux-screencast-picker` (the path the caller check
   lists; a compiled executable, not a script), would call `PendingRequests`
   to show who is asking and what was chosen last time, `Answer` before it
   prints its selection (see [How the picker says
   "remember"](#how-the-picker-says-remember)), and `RememberedApps`/`Revoke`
   from a settings page.
5. **Harden the systemd unit** (`data/xdg-desktop-portal-hyprnux-screencast.service`),
   once it can be tried for real: `ProtectSystem=` with `ReadWritePaths=` for
   the state folder only, `PrivateTmp=`, `RestrictNamespaces=`,
   `SystemCallFilter=` and `RestrictSUIDSGID=`. Not done in this package: each
   directive can stop the relay from starting or from reaching the bus, its
   state file or the desktop files it reads, and only a real session shows
   which, so the list is written down here and left for the hook-up.
6. **Purge the old tokens from the frontend's permission store** at hook-up
   time. Tokens an earlier routing let the frontend store (xdph's, with
   `persist_mode` 2) stay there under their app ids, and xdph restores a source
   without a picker for whoever presents one when the relay is not in the path.
   The relay drops what an app presents to it, but the store is the frontend's
   and the relay does not touch it (see [Revocation](#revocation)): clear it
   once, when the routing changes.

## Not covered

- Nothing ran against the real portal frontend or the real xdph; the tests
  use a fake frontend and a fake backend on a private bus, which keep only
  the contract of the interface description. xdph's behavior above is read
  from its public sources (v1.5.0), not observed.
- How xdph answers a replay with `persist_mode` 0, whether it rotates the
  restore data on a replay, and whether its `Closed` is a broadcast (the
  relay only listens to broadcasts).
- Whether the frontend falls back to the next backend when the relay is
  down; list `hyprland` after it and check on a live session.
- Concurrent sessions that start before a choice completes (see above).
- The `app_id` itself: the relay trusts the frontend's value, and a host app's
  value is forgeable.
- What the frontend does with `persist_mode` 0 and no `restore_data` in a
  `Start` answer (it should store nothing), and how an app that asked for
  persistence copes with a token that never comes: not observed here.
- The caller check against a pid reused between the credentials call and the
  `/proc` read, or a program that `exec`s into a listed one after connecting.
  The ` (deleted)` suffix is tested on the path alone (a unit test), not on a
  program that is really updated while it runs.
- The loss of a frontend is tested by the frontend letting go of its name on a
  private bus; a frontend connection that really dies (and the daemon's two
  signals that follow) is covered for what the signals say, by a table on the
  signal's three names, not by killing a process. Whether xdph dismisses a
  picker or ends a capture when told to close its request or its session is
  not observed here.
- A real picker of ours: the flow of [How the picker says
  "remember"](#how-the-picker-says-remember) is tested with a fake picker (the
  test program calls `PendingRequests` and `Answer` while a fake backend holds
  `SelectSources`). Whether xdph hands back restore data for every selection
  that carries the flag `r`, and which row a picker serves when several
  requests are in progress, are not observed here.
