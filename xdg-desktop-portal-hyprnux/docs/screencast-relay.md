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

**Nothing routes to the relay.** This package ships the binary, a D-Bus service
file, a systemd user unit, a `.portal` file (`data/hyprnux-screencast.portal`,
which only makes the name known to the frontend), the picker launcher (see [The
picker launcher](#the-picker-launcher)), and the link and the service drop-in
that put the launcher in front of xdph's own picker, but no `portals.conf`: the
portal frontend never calls the relay until the routing names it (see
[Hook-up](#hook-up)). The launcher is what xdph runs once xdph has started
again after the install; it falls back to xdph's own picker whenever the shell
cannot take part, and works without the relay.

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
`app_id` when a desktop file of that id exists: the Hyprnux desktop
application launcher, which the shell uses for all of these, starts each app
in its own systemd scope named `app-hyprnux-<id>-<random>.scope`. Apps
started by a compositor `exec`, a keybind or a terminal do not run in an
`app-` unit of their own and have an empty id.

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
| a same-app session opens less than 5 s after the user's choice, same question | the choice is replayed to xdph from memory (its restore data in `SelectSources`, `persist_mode` 2): no picker, and it goes to xdph in its turn (see [The queue](#the-queue)). The data goes to xdph only, never to the app |
| any other request of a host app (after 5 s, after a restart, any other time) | the picker shows, whatever the preference says |
| the user chose in xdph's own picker (no `Answer`), with "remember" on (restore data with `persist_mode` 2 in the `Start` answer) | the preference is written (kind, output or window class, readable name, date; for a region its rectangle, for a workspace its name) |
| the same, with "remember" off (no restore data, or a lower mode) | nothing changes: nobody said no, and an old preference stays. It goes only by an explicit "no" (`Answer(request, false)`) or by `Revoke` |
| the user chose in a picker of ours that called `Answer(request, remember)` | the answer decides: `true` writes the preference when the `Start` succeeds, `false` erases it (an explicit "no"). The restore data the backend returns serves the same gesture only (memory, 5 s) and says nothing about "remember" |
| the backend grants a source that is not a coherent answer to the question (see below), or one with nothing a picker could find it by | the grant goes through; nothing is replayed and nothing is kept |
| the `Start` is cancelled, refused or gets no answer after an `Answer` | the answer is dropped: nothing is written, nothing is erased |
| xdph refuses or the user cancels a replayed `Start` | the same-gesture memory is erased; the preference stays |
| the user cancels a fresh choice, or xdph refuses it | nothing is learned, nothing is erased |
| xdph does not answer (gone, no reply) | the error is returned as it is, nothing is learned, nothing is erased |

Whatever the row, an app is never handed a restore token (next section).
Only one stream of one known source type that fits the types asked is ever
remembered. A monitor or a window fits a question that asked for it. A
**virtual** source, which is what xdph announces for a rectangle of a screen
(a region) and for a workspace, fits a question that asked for monitors or for
virtual sources: it is screen content, and an app that wants "a screen" may be
given one. It never fits a question that asked for windows only, and a
question with no type (which a malformed one reads as) is answered by nothing.
The same rule applies to the same-gesture replay: a granted region or
workspace is replayed for the very same question and for no other.

What a preference says about a virtual source depends on what the backend's
restore data holds. A **region** has its screen (`output`) and a rectangle
(`geometry`, four unsigned numbers in logical pixels: x, y, width, height, with
a width and a height of at least 1 and none above 2^31 - 1, which xdph itself
refuses): the preference is that screen and that rectangle. A **workspace** has
its name (`workspace`): the preference is the name. Its id is **not** kept: xdph
numbers workspaces for one picker request and the number means nothing the next
time, while a name is what a user can recognize. A virtual source with neither
(or a rectangle that makes no sense) is granted for the same gesture but kept
as nothing, like any target a picker could not find again.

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

A session that starts before the first one's choice was made is decided when
it arrives: there is nothing to replay yet, so it shows its own picker, in its
turn (see [The queue](#the-queue)).

## What is retained, and where

`$XDG_STATE_HOME/hyprnux/screencast-relay.json` (usually
`~/.local/state/hyprnux/`), format version 2, written only for a choice made
with "remember" on:

```
app_id, target_type (1 monitor, 2 window, 4 virtual), target_output (a
monitor's or a region's screen), target_class (a window's class), target_name
(readable; a workspace's name), saved_at, and for a region only, the optional
key target_rect ([x, y, width, height])
```

That is all the disk holds. **No restore data, no token, no window handle, no
window title, no workspace id, no image, no PipeWire id.** xdph's restore
payload carries no window title (its keys are `output`, `geometry`,
`workspace`, `windowHandle`, `windowClass`, `timeIssued`, `token`,
`withCursor`), so a window is preselected by class, a region by its screen and
rectangle and a workspace by its name.

A virtual entry is one of two things. A **region** has a screen in
`target_output`, no class and a `target_rect` of four unsigned numbers (the
width and the height at least 1, none above 2^31 - 1). A **workspace** has its
name in `target_name`, an empty output and class and no `target_rect`. Every
other entry has the keys it has always had, so a file with no region is the
file it was.

The format version stays 2: the one new key is optional, and a file written
before it existed is read in full. On read, an entry is left out when its
`target_rect` is not four unsigned numbers, when it is on anything but a
region, or when it is a virtual entry that is neither of the two shapes above
(an older relay kept a region as its screen alone, which cannot be found again
as a region). A file of the first format (which kept restore data) is read as
nothing and is replaced by the next write. The same-gesture memory, with its
restore data, lives in the relay's process only, for 5 seconds, and is never
written or handed to anyone.

The relay logs on stderr (the user's journal) each replay and each file it
does not read or cannot write. A replay line does not name the app; set
`HYPRNUX_SCREENCAST_DEBUG=1` in the relay's environment to add the app id (and
the program of a refused control call, and a `Close` the backend did not take,
see [When the frontend goes away](#when-the-frontend-goes-away)).

- The folder is created `0700`, the file `0600`, written to a temporary file
  next to it, synced, and renamed over the old one.
- The file is read only at start, and only when the folder and the file are
  owned by this user, are not links, the file is not group- or
  other-accessible and the folder is not group- or other-writable. Anything
  else (damaged, too big, another version, a bad entry) means nothing, or
  only that entry, is remembered; the relay never fails on it.
- Bounds: 64 apps (the newest win), 256 KiB for the file, 128 bytes for each
  of the output, the class and the name, 255 for the app id.
- A desktop file read for an app's name and icon (the control interface shows
  them) comes from the folders that belong to that app: an id that is an
  installed Flatpak app is read from the exports of the Flatpak installations
  that hold it (the system one, then the user's) and from nowhere else, and any
  other id from the system folders first and the user's own folder last. A file
  of the same name dropped in a folder an app may write to cannot put another
  name and icon on a share card. Only a regular file is read (a named pipe in
  place of one is skipped, so the reader never blocks on it), and at most 64 KiB
  of it.

## The relay's own interface

`org.freedesktop.impl.portal.desktop.hyprnux.ScreenCastRelay`, on the same bus
name and object, for a picker and a settings page:

| Method | Returns |
|--------|---------|
| `PendingRequests()` | `a(sssbusssxsuu)`, one row per request in progress, the oldest first: `app_id` (cleaned, see below), readable name (the app's `.desktop` `Name`, else the id), icon name (`Icon`, else empty), whether a preference may be kept for that id, then the preference the relay holds for that app: kind (`0` and empty texts when none; see below), output, window class, readable name, date (unix seconds), the request's id, the source types the app asked for (`types`) and the phase of the request (`phase`) |
| `Answer(sb)` | `()`: `request` (an id from `PendingRequests`), `remember` (what the user chose in the picker). Accepted for a request that is being asked (phase 0) or in `Start` (phase 1), once; refused for one that waits for its turn (phase 2) |
| `RememberedApps()` | `a(sssusssx)`: `app_id` (cleaned, see below), name, icon, kind, output, window class, readable name, saved at (unix seconds) |
| `Revoke(s)` | `b`: whether there was a preference; also forgets the same-gesture memory |
| `RevokeAll()` | `u`: how many preferences went |
| property `version` | `u` = 4 (1 had neither the request id nor `Answer`; 2 had no `types` and no `phase`; 3 had no kinds 3 and 4) |

No reply carries restore data or a token: the relay does not keep any on disk
and never hands out the one in memory.

**`types` and `phase`.** `types` is the portal's mask of the source types the
app asked for in `SelectSources` (1 monitor, 2 window, 4 virtual). An app that
gives no `types` at all asks for the portal's default, monitors, so its row
says 1 and what it is given is kept as for a question of 1. The row says 0
only for a question whose `types` is there and is not a mask (a 0, or a mask
with a bit the portal does not know), which never matches a grant and is
never a mask that could read as "anything". `phase` says which call the row
is: 0, `SelectSources`, which is
where xdph shows its picker, so a request waiting for the user's choice; 1,
`Start`, the choice is made and the backend is starting the capture, so no
picker is up for it; 2, a `SelectSources` held back until the one before it has
ended (see [The queue](#the-queue)), so no picker is up for it either. A picker
is for the row whose phase is 0, of which there is at most one.

**The preference's kind.** 1 is a monitor (`output` is its name), 2 a window
(`window class` is its class), 3 a region of a screen and 4 a workspace; 0, with
empty texts, is none. A **region** has the screen in `output` and its rectangle
in the `window class` column, as `x,y,width,height`: four plain decimal numbers
of logical pixels, separated by commas, no sign and no blank. A **workspace**
has its name in `readable name` (and nothing in `output` and `window class`);
its id is not in any reply, since xdph numbers workspaces for one picker
request only. The columns are the same for every kind and in both methods; a
client that does not know a kind should take it for no preference.

### The queue

xdph runs one picker at a time and gives its launcher no way to say which
request it is serving. A launcher that took "the oldest request in the choice
phase" could then put the second app's name and preselection on the first app's
picker, and the answer for "remember" would land on the wrong request. So the
relay hands xdph a single `SelectSources` at a time:

- a request that arrives while another is with xdph is listed with phase 2 and
  waits for the one before it to end. The wait is a future woken by the end of
  the previous request; nothing is timed;
- a request that ends, is closed before it was sent to xdph, or whose
  frontend goes away gives its turn on, so an abandoned request never holds
  the others up. One closed before it was sent, whether it waits or has been
  given the turn and has not called yet, is never sent to xdph and is
  answered as a cancelled request is. The relay reads the request again with
  the turn in hand, just before the call: xdph does not know a request it has
  not been sent, so a `Close` forwarded to it would be lost and the call
  would still go out. A `Close` after the call has gone out is forwarded to
  xdph, and a request closed that way keeps the turn until xdph answers, so
  the next one is not asked beside it;
- a queued request cannot be answered (`org.freedesktop.DBus.Error.Failed`,
  `this request is not being asked yet`): no picker is up for it;
- a request path that is already listed is refused
  (`org.freedesktop.DBus.Error.InvalidArgs`) rather than replacing the row that
  holds the turn;
- a replayed request shows no picker, so it has no row of its own and nothing
  can be answered for it (`org.freedesktop.DBus.Error.InvalidArgs`), but it
  takes its turn like any other: it waits for the requests ahead of it, and it
  holds the turn while it is with xdph, so the ones that come behind it wait
  for it. No `SelectSources` ever reaches xdph beside another, replayed or
  not: there is a single place in the relay that sends one, and it sends it
  with the turn. So a picker that xdph opens for whichever request is with it
  can only be the one row in phase 0, and a launcher that xdph runs for a
  replay finds no row in phase 0 and goes on without an app, as it does for a
  `Start`. A replay that comes while a picker is up waits for the user's
  choice there, like the others.

A launcher that meets two rows in phase 0 (a relay that does not queue) takes
none and goes on without an app.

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
| `/usr/lib/hyprnux/hyprnux-screencast-picker` | the launcher of our picker (see [The picker launcher](#the-picker-launcher)) |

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
builds: the code is compiled out) read more paths, separated by `:`, from
`HYPRNUX_SCREENCAST_TEST_CALLER_EXE`, so the test programs can call (the test
program, and the built launcher); the test suite needs a debug build for that
reason.

What this is worth, honestly: **a reduction of surface, not a security
boundary.** A process of the same user can start `quickshell` with a
configuration of its own (it runs whatever QML it is given) or inject code
into a running one, and then it passes. Credentials are read when the call
arrives; a process id can be reused, and a process can `exec` a listed program
after connecting. The check keeps out the ordinary case: a script, a helper of
a browser extension, a compromised app that merely finds the bus name and
calls it.

What an attacker who gets through gains at worst: the list of apps and what
they were last shared with (a monitor name, a window class, a part of a screen
or a workspace name), the ability to make the picker show again (`Revoke`), and the ability to see which app is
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

- Reading the file: the apps and the monitor names, window classes, screen
  parts or workspace names they were last shared with. No restore data, no
  token, no image.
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
  changes nothing here; with `HYPRNUX_SCREENCAST_DEBUG=1` the relay writes one
  line for each `Close` that failed (a request or a session, its path and the
  error), since a backend that goes on with a picker or a capture nobody can
  stop is worth knowing about when debugging. Without it, nothing is written:
  an absent backend is an ordinary case.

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

**The one-time purge.** Tokens an earlier routing let the frontend store (xdph's,
with `persist_mode` 2) stay in that store under their app ids, and xdph restores
a source without a picker for whoever presents one when the relay is not in
the path. So, at its first start, the relay empties the `screencast` table of
the user's permission store
(`org.freedesktop.impl.portal.PermissionStore`: `List("screencast")`, then one
`Delete("screencast", id)` for each entry), on a thread of its own, so the
portal is never delayed by it. Then it writes the marker
`$XDG_STATE_HOME/hyprnux/screencast-tokens-purged` (`0600`, next to the
preferences) and does not purge again.

- A failure never keeps the relay from starting. A store that is not on the
  bus, a `List` or a `Delete` that fails: one line on stderr says the tokens
  could not be emptied and that the next start will try again, and there is no
  marker. One entry that will not go does not keep the others: the rest are
  still deleted.
- A table that does not exist (the store answers `NotFound`) means nothing was
  ever stored: the marker is written.
- The log says how many tokens went and never names one. The relay never reads
  a token's content.
- A marker that is a link, or that others could have written, or in a folder
  others can write in, does not count: the purge runs again, which is harmless.
- The marker says "done once". A token the portal stores after that is not
  the relay's business: no app is handed one through the relay (see [No restore
  token for an app](#no-restore-token-for-an-app)), so nothing new is stored
  through it.

## How the picker says "remember"

There are two cases, and `finish_start` tells them apart by whether the
exchange got an `Answer`.

**xdph's own picker (no `Answer`).** The relay learns "remember" from the
backend: xdph (v1.5.0) puts `restore_data` with `persist_mode` 2 in the `Start`
answer only when the picker printed the remember flag `r`.

- restore data with mode 2 in the answer: "remember" is on, the preference is
  written;
- no restore data, or a lower mode: "remember" is off, and nothing changes. An
  older preference stays: this exchange never said no (the launcher prints no
  `r` flag when its `Answer` was refused or the relay was out of reach, and the
  user was then never asked), so a failure or a refused caller must not wipe
  what the user chose. A preference goes by an explicit "no" (`Answer(request,
  false)`, from a caller the control interface lets in) or by `Revoke`;
- a cancel, a refusal or no answer: nothing changes.

The stock xdph picker does not ask the relay and preselects nothing.

**A picker of ours (`Answer`).** Our launcher prints the flag `r` only after
its `Answer` succeeded (see [The picker launcher](#the-picker-launcher)). xdph
returns restore data only then, and the same-gesture replay needs it (Chrome
and Electron open two or three sessions for one share, and the user ticked
nothing for the second and third). So restore data in the answer no longer
means the user wants to be remembered, and the picker says it explicitly. When
the `Answer` is refused or the relay is absent, the line goes out without the
flag: nothing is then replayed, the next session shows the picker again, and
the relay learns nothing from the backend's answer, which carries no restore
data. The whole flow:

1. xdph runs our picker for a `SelectSources`. The relay has already listed
   the request.
2. The picker calls `PendingRequests()`, finds the request, reads the
   preference of the asking app and preselects it (kind 1, the output; kind 2,
   the window class; kind 3, the screen and the rectangle; kind 4, the
   workspace's name). It always lets the user choose. The rows are oldest
   first. A replayed request is never listed (it shows no picker), though it
   queues like the others. The relay
   hands xdph one `SelectSources` at a time, replays included (see [The
   queue](#the-queue)), so
   the request xdph asked the picker about is the one row whose `phase` is 0
   (waiting for the choice): a `Start` in progress and a request that waits
   for its turn are listed too, though xdph shows no picker for them, and
   their rows say so.
3. The user chooses and ticks, or not, "remember" (the picker's own box).
4. **Before printing anything**, the picker calls
   `Answer(request, remember)`. Once the picker prints its selection xdph
   answers the `SelectSources`, the request is over and an `Answer` would be
   refused.
5. The picker prints `[SELECTION]r/…` when the `Answer` succeeded, the flag `r`
   whatever the box said, then the rest of the line as xdph's picker protocol
   defines it. When it did not, it prints `[SELECTION]/…`.
6. The relay reaches `Start`: `remember = true` writes the preference (the
   chosen source: kind and output, class, rectangle or workspace name) when the
   `Start` succeeds; `remember = false` erases the preference, an explicit "no". The restore data xdph returns is
   kept in memory for the same gesture, 5 seconds, towards xdph only, and is
   never read as "remember". The `Start` answer to the app carries no restore
   token in either case.

If the user cancels, the picker calls nothing; whatever follows (a `Start`
that is cancelled or fails) teaches nothing, and an `Answer` already given is
dropped with it. If the exchange got no `Answer` (a picker that does not call
it, or xdph's own), step 6 is the first case above. An app that brought
restore data itself is a request like any other (the data is dropped, the
picker shows) and its `Answer` works as usual.

## The picker launcher

`hyprnux-screencast-picker` (`src/picker/`, a third binary of this package,
installed at `/usr/lib/hyprnux/hyprnux-screencast-picker`) is what xdph runs
in place of its own `hyprland-share-picker`. It draws nothing: the shell does,
and the launcher is the glue that keeps the contract of xdph's picker on one
side, the shell's socket on the other, and the relay's `Answer` in between.

**What xdph does** (v1.5.0, read from its sources, not observed): for each
`SelectSources` that needs a choice it runs `hyprland-share-picker` (found
through its `PATH`) and waits for it, with no time limit, with `--allow-token`
only when the box should start ticked. It gives three environment variables:
`XDPH_WINDOW_SHARING_LIST` (windows, `{handle}[HC>]{class}[HT>]{title}[HE>]{map}[HA>]`,
the handle in decimal), `XDPH_OUTPUT_SHARING_LIST` (screens,
`{len}:{name}:{x}:{y}:{w}:{h};`, the position and the size in logical pixels,
the position possibly negative, `len` being the length of the name in bytes,
since a name may hold a colon) and `XDPH_WORKSPACE_SHARING_LIST_V3`
(workspaces, `{id}[HN>]{len}:{name}[HM>]{count}:` then, for each screen it is
shown on, `{len}:{name}`, then `[HE>]`; the id is a number xdph makes up and
means something for this request only). The third is optional: an xdph that
does not give it, or has no workspace to offer, gives none. It reads one line of standard output, `[SELECTION]<flags>/<target>`: of
the flags only `r` matters, and a missing `[SELECTION]` is a cancelled request.
The exit code is ignored. The targets it accepts are `screen:<name>` (a screen
on its list), `window:<handle>` (a window on its list), `workspace-id:<id>` (a
non-zero id on its workspace list) and `region:<screen>@<x>,<y>,<w>,<h>` (a
screen on its list, cut at the first `@`; four unsigned numbers, the width and
the height not zero, none above 2^31 - 1).

**What the launcher does**, in order:

1. Reads its arguments and the three lists (the workspace list may be absent
   or empty: then there are no workspaces, and everything else works as it did).
   It parses the screens with their rectangles and the workspaces with their
   ids, to check the shell's answer against; the raw lists are forwarded
   as they came.
2. Connects to the shell's socket, `$XDG_RUNTIME_DIR/hyprnux-share-picker.sock`,
   within 2 seconds (the delay it also has for handing the shell a line: a
   connection to a socket whose queue is full waits for room in it, and a frozen
   shell must not keep xdph waiting), and checks the peer through the kernel
   (`SO_PEERCRED`): the same user, and `/proc/<pid>/exe` is `/usr/bin/quickshell`
   (the same rule as [the caller check](#who-may-call-it), the ` (deleted)`
   suffix included). The check is made before the launcher sends anything, so
   nothing about the request goes to a process that is not the shell.
3. Asks the relay, if it is on the bus, for the row of `PendingRequests`
   whose phase is 0 (there is at most one, see [The queue](#the-queue); with two
   it takes none): the app's name and icon, the preference kept for it, the
   types it asked for, and whether "remember" may be offered. The launcher never
   starts the relay: it asks the bus whether the name has an owner first, and
   both of its calls to the control interface carry the no-auto-start flag, so a
   relay that exits between the check and a call is an error, not a service the
   bus starts for it. A relay that is absent, or refuses the launcher, or has no
   such row, means: no app, no preference, no "remember", the lists as they
   are.
4. Sends the shell one request (JSON, one line) and waits for its answer.
5. Checks the choice against the lists, calls `Answer(request, remember)`, and
   only then prints the line.

**The socket.** One JSON object per line, in each direction, `"v": 1`; a line
is at most 64 KiB. A message with another version or another `id`, or that does
not parse, is ignored.

| From | Message |
|------|---------|
| launcher | `{"v":1,"id","tokenDefault":bool,"relay":bool,"types":u32,"app":{"name","icon"}\|null,"remembered":REMEMBERED\|null,"outputs":raw,"windows":raw,"screens":[{"name","x","y","width","height"},...],"workspaces":[{"id","name","outputs":[name,...]},...]}` |
| shell | `{"v":1,"id","shown":true}`, within 2 seconds of the request |
| shell | then `{"v":1,"id","chosen":{"target","remember"}}`, or `{"v":1,"id","cancelled":true}`, or `{"v":1,"id","busy":true}` |
| launcher | `{"v":1,"id","close":true}`: the launcher gives up, the shell closes its picker |

`REMEMBERED` is what the relay keeps for the app, one of:

| Preference | Shape |
|------------|-------|
| a screen | `{"kind":"screen","id":<screen name>,"windowClass":""}` |
| a window | `{"kind":"window","id":"","windowClass":<class>}` |
| a part of a screen | `{"kind":"region","output":<screen name>,"rect":[x,y,width,height]}` |
| a workspace | `{"kind":"workspace","name":<workspace name>}` |

The contract grows by additions only: every field the request had keeps its
shape, `outputs` and `windows` are still the raw lists, and the first two
preferences are written as they always were. The version stays 1.

`relay` says whether `remember` can mean anything (a row was found and a
preference may be kept for that app); `outputs` and `windows` are the two raw
lists, which the shell parses and the launcher only forwards. `screens` and
`workspaces` are the screens and the workspaces the launcher parsed from xdph's
lists, which are the ones it checks the answer against. A screen carries its
logical rectangle (`x` and `y` may be negative; all four keys are left out for a
screen whose geometry did not read, which takes no region). A workspace carries
its `id`, which is good for this request only (the name is what stays the same
from one request to the next), and the names of the screens it is shown on.
`workspaces` is empty, and not absent, when xdph gave none. `tokenDefault` is
`--allow-token`. `types` is the mask the app asked for, never 0 once the relay
answered (a 0 from the relay is sent as 1, see **The `types` mask** below); it
is 0 only when no relay said what was asked. The launcher never sends a 0 for
a request the relay answered; a shell that meets `types` 0 with `relay` true
should read it as 1 too, the same rule.

**The choice is validated.** The target is not trusted. It must hold no CR or
LF and be no more than 4096 bytes, and be one of:

- `screen:<name>`, with a name on the screen list;
- `window:<digits>`, with a handle on the window list;
- `region:<screen>@<x>,<y>,<width>,<height>`: the screen is on the list and its
  size is known, the four numbers are plain decimal digits (no sign, no blank,
  no zero in front of another digit), the width and the height are at least 1,
  none is above 2^31 - 1, and the rectangle lies inside the screen
  (`x + width` no more than its width and `y + height` no more than its height,
  in checked arithmetic). The screen is the part before the first `@`, which is
  where xdph cuts, so a screen whose name holds an `@` takes no region;
- `workspace:<id>`, or `workspace-id:<id>` (xdph's own word), with a non-zero id
  that is on the workspace list.

and nothing else. What is printed for xdph is not the shell's text but a line
built again from the values that were read: `region:<screen>@x,y,w,h` and
`workspace-id:<id>`. A target that is not valid prints nothing.

**The `types` mask.** An app that gives no `types` in `SelectSources` asks for
the portal's default, which is monitors (1), not "anything". The relay lists
such a request with `types` 1 and keeps what it is given as it keeps it for a
question of 1. A `types` that is there and is 0, or holds a bit the portal does
not know, is not a mask: the relay lists it as 0 and never matches or keeps
anything for it. The launcher reads what the relay lists, and a 0 reads as 1:
monitors, never "anything". So, once the relay has answered, the launcher's
mask is never 0, and it is the mask it sends to the shell as `types`. When
there is no relay (absent, refused, no word in time, or no request waiting for
a choice) the launcher does not know what the app asked: it sends `types` 0
and allows every kind on the lists, as xdph's own picker does.

**Which kinds an app may be given** follows that mask: a screen needs the
monitor type (1), a window the window type (2), and a region or a workspace the
monitor type (1) or the virtual type (4), since xdph announces both as a
virtual source and they are screen content, which an app that asked for
monitors may be given too. An app that asked for windows only gets neither a
screen, a region nor a workspace, and one that asked for monitors only (or
for the default, or with a 0) does not get a window. With no relay (mask
unknown, 0) every kind is allowed.

`Answer` is called first (the value is `remember` of the choice and whether the
relay said it may be kept); the line is `[SELECTION]r/<target>` only if it
succeeded, else `[SELECTION]/<target>`. A cancelled request prints nothing and
exits 0. A choice that is not valid prints nothing, calls no `Answer` and exits
1.

**Fallbacks: sharing must always stay possible.** When the shell cannot take
part (the socket is absent or refuses, a connection that is not made in 2
seconds, the peer is not the shell, no acknowledgement in 2 seconds, `busy`, or
the socket closes before the answer)
the launcher runs xdph's own picker, `/usr/bin/hyprland-share-picker`, by that
absolute path (never found through `PATH`, which would find the launcher's own
link), with the same arguments and the same environment. If that program is
not there, it prints nothing, says so on stderr and exits 1. When no
acknowledgement came, or `busy` came after it, it sends `close` first, so the
shell does not leave a picker up. Once the shell acknowledged, the launcher
waits at most 5 minutes for a choice; after that it sends `close`, prints
nothing and exits 1, and does not run the second picker (two pickers would be
two windows to deal with).

**What it writes.** Only the selection line on standard output. Diagnostics
go to standard error (the journal of xdph's service); anything that names an
app, a window or a target only with `HYPRNUX_SCREENCAST_DEBUG=1`.

**Test hooks.** Debug builds only (compiled out of release builds, whose
profile sets `debug-assertions = false` in `Cargo.toml` so that a change to the
profiles cannot turn them on), read from the environment: `HYPRNUX_SCREENCAST_TEST_SHELL_EXE` (the program accepted as
the shell, in place of quickshell), `HYPRNUX_SCREENCAST_TEST_ORIGINAL_PICKER`
(the program run in place of `/usr/bin/hyprland-share-picker`) and
`HYPRNUX_SCREENCAST_TEST_TIMEOUTS_MS` (relay, acknowledgement and choice
timeouts, in milliseconds).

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
- **A workspace id in the preference.** Not kept: xdph numbers the workspaces
  of one picker request and the number means nothing the next time. The name
  is what a user can recognize, and what the picker preselects by.
- **A virtual source as an answer to a question whose `types` is 0.** A `types`
  of 0 is not a mask, it is also what a malformed question reads as, and a
  malformed question must never match a grant; so a region or a workspace
  answers a question for monitors or virtual sources, and a question whose
  `types` is 0 is answered by nothing and remembers nothing. This is not a
  question that gave no `types`: that one asks for the default, monitors, and
  is answered and remembered as a question of 1. (The launcher reads a 0 from
  the relay as 1, monitors, and allows every kind only when there is no relay
  to say what was asked: it only checks what the shell chose against the
  lists it was given.)
- **Erasing a preference when no restore data came back.** Not taken: the
  absence of restore data does not say the user declined (the launcher prints
  no `r` flag when its `Answer` was refused or the relay was out of reach, and
  the user was then never asked), so a failure or a caller that is refused would
  wipe what the user chose. Only an explicit "no" or `Revoke` does.
- **A new column or method for the new kinds of preference.** Not taken: kinds 3
  and 4 reuse the columns of the rows (the rectangle in the window class
  column), and the interface's version says it, so no signature changes.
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

What it takes to put the relay and the launcher in the path. The package
installs the files of steps 1, 3 and 4 and nothing else: no `portals.conf`
(step 2), no hardening (step 5), no script, no `systemctl`, and nothing is
written in the user's folder (xdph reads its own picker setting only there,
`screencopy:custom_picker_binary` of `~/.config/hypr/xdph.conf`, so step 4 goes
through xdph's `PATH` instead).

1. The portal file `data/hyprnux-screencast.portal`, installed as
   `/usr/share/xdg-desktop-portal/portals/hyprnux-screencast.portal`:

   ```
   [portal]
   DBusName=org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast
   Interfaces=org.freedesktop.impl.portal.ScreenCast;
   ```

   It only makes the name known to the frontend. It has no `UseIn=`
   (deprecated): whether declaring the interface alone would route calls to the
   relay is not documented, so the routing is left to `portals.conf`.
2. In `hyprland-portals.conf` (hyprnux-os):
   `org.freedesktop.impl.portal.ScreenCast=hyprnux-screencast;hyprland`. Not
   done by this package: it is the one step that makes the frontend call the
   relay.
3. The daemon, installed as `/usr/lib/xdg-desktop-portal-hyprnux-screencast`,
   `data/org.freedesktop.impl.portal.desktop.hyprnux.ScreenCast.service` in
   `/usr/share/dbus-1/services/` and
   `data/xdg-desktop-portal-hyprnux-screencast.service` in
   `/usr/lib/systemd/user/`. xdph keeps its own `.portal` and is started by
   D-Bus activation when the relay first calls it.
4. The picker launcher, installed as `/usr/lib/hyprnux/hyprnux-screencast-picker`
   (the path the caller check lists; a compiled executable, not a script), and
   a link to it that xdph finds under its own picker's name, made at install:

   ```
   /usr/lib/hyprnux/xdph-path/hyprland-share-picker -> ../hyprnux-screencast-picker
   ```

   xdph finds its picker through its `PATH`, so a drop-in of its user service,
   `data/hyprnux-picker.conf`, installed as
   `/usr/lib/systemd/user/xdg-desktop-portal-hyprland.service.d/hyprnux-picker.conf`,
   puts that folder first:

   ```
   [Service]
   Environment=PATH=/usr/lib/hyprnux/xdph-path:/usr/local/sbin:/usr/local/bin:/usr/bin
   ```

   The drop-in belongs to that one service, `xdg-desktop-portal-hyprland.service`,
   and to no other. The unit xdph installs sets no `Environment=` of its own
   (read from `xdg-desktop-portal-hyprland` 1.5.0-3), so the line above is the
   whole `PATH` it gets: the private folder, then the system's folders. A
   `PATH` the user manager holds is replaced for this service, not extended.
   The launcher runs the original by its absolute path,
   `/usr/bin/hyprland-share-picker`, so the link is never found by itself.
   Remove the package and the link and the drop-in go with it: xdph runs its
   own picker, as before. The shell side (the socket
   `$XDG_RUNTIME_DIR/hyprnux-share-picker.sock`, and the window it draws) is
   the shell's own work. That `/proc/<pid>/exe` of a program started through
   the link is the launcher's file, and not the link's, is expected (the
   kernel resolves it) but not observed (see [Not covered](#not-covered)).
5. **Harden the systemd unit** (`data/xdg-desktop-portal-hyprnux-screencast.service`),
   once it can be tried for real: `ProtectSystem=` with `ReadWritePaths=` for
   the state folder only, `PrivateTmp=`, `RestrictNamespaces=`,
   `SystemCallFilter=` and `RestrictSUIDSGID=`. Not done in this package: each
   directive can stop the relay from starting or from reaching the bus, its
   state file or the desktop files it reads, and only a real session shows
   which, so the list is written down here and left for after the real trial.
6. The old tokens of the frontend's permission store need no step of their
   own: the relay empties them at its first start (see
   [Revocation](#revocation)).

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
  "remember"](#how-the-picker-says-remember) is tested with the launcher
  against a fake shell on a socket, a fake original picker and a fake backend
  that holds `SelectSources`, on a private bus. Whether xdph hands back restore
  data for every selection that carries the flag `r`, and whether the one row
  in phase 0 is always the request xdph is asking about (that xdph runs its
  picker only for the `SelectSources` the relay forwarded, one at a time), are
  not observed here.
- A region and a workspace against a real xdph: that xdph announces both as a
  virtual source, that its restore data holds `output` and a `(uuuu)`
  `geometry` for a region and `workspace` (the name) for a workspace, and that
  it takes the lines `region:<screen>@x,y,w,h` and `workspace-id:<id>`, are read
  from its v1.5.0 sources and not observed. Nor is how a real shell draws and
  answers for them.
- The queue where a `Close` reaches a request just as its turn is granted:
  the unit tests place it at each point of the request's state (before the
  turn, with the turn and before the call, after the call), but no test over
  the bus can put a message between the turn and the call, which takes
  microseconds and has no hook. A `Close` that comes after the request is
  marked as sent and before its call is written is forwarded, and on the bus
  it could in theory reach xdph before that call: xdph would then not know it,
  and could keep a picker up for a request the app closed. No other request's
  row is touched by that, since the closed one keeps the turn until xdph
  answers.
- The no-auto-start flag on the launcher's two calls to the relay (a relay
  that is simply absent is tested, a relay that exits between the check and a
  call is not).
- The launcher under a real xdph: that xdph runs it through the link and waits
  for it, that it accepts the line, that `/proc/<pid>/exe` of a program started
  through a link is the link's target, and the shell's side of the socket (the
  tests play the shell). The 5-minute and 2-second limits are tested with
  reduced durations.
- The drop-in under a real user manager: that its `Environment=PATH=` replaces
  the `PATH` the manager holds for xdph's service, that xdph's D-Bus activation
  goes through that unit (`SystemdService=` in its service file) so that the
  drop-in applies, and that xdph's child finds the link first. Read from the
  unit and the service file xdph installs, not observed.
- The permission store: the error it answers for a table that does not exist
  is taken to be `org.freedesktop.portal.Error.NotFound`, which was not
  checked against the real store; the purge is tested against a fake store.
  If the name is another, a store with no such table reads as a failure: no
  marker is written, the purge is tried again at each start, and it empties the
  table as soon as there is one.
