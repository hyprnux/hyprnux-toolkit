---
title: Third-party theming
description: "How GTK, libadwaita and Qt apps are made to look like Hyprnux: what the theme draws, the values file it reads, how X11 apps are scaled, and the limits of each toolkit."
audience: contributor
---

# Third-party theming

Apps that are not built on `hyprnux-ui` (GTK 3, GTK 4, libadwaita, Qt 5, Qt 6 and KDE apps) read as part of Hyprnux through three parts: a GTK theme (`hyprnux-gtk-theme/`), a Qt style (`hyprnux-qt-style/`) and a libadwaita layer, which the GTK theme package builds. The Qt style comes in two packages: `hyprnux-qt-style` for Qt 6, on every Hyprnux desktop, and `hyprnux-qt5-style` for Qt 5, which you install only if you want it. They share the colors, fonts, corner radii, control shapes, focus ring and glass window background of the Hyprnux apps, and they read one values file written by `hyprnux-desktop-sync`.

## What can and cannot be themed?

Third-party apps get the same look as far as the toolkit allows. These are out of reach:

- per-element liquid glass: GTK CSS has no backdrop blur, and Qt widgets paint into one buffer;
- an app's layout and its own animations;
- Flatpak libadwaita apps, which ignore host CSS and only get the portal;
- web and Electron content.

## What does the theme draw, and what does it inherit?

The theme owns what shows and inherits the long tail:

| Toolkit | Engine kept | What Hyprnux owns |
|---------|-------------|-------------------|
| GTK 3 | adw-gtk3 (forked SCSS) | the whole theme, generated from the tokens |
| GTK 4 without libadwaita | the same fork (its gtk-4.0 part) | the same |
| libadwaita | Adwaita's own stylesheet | a bounded override layer: the families below, nothing else |
| Qt 6 Widgets and Kirigami | Fusion under a `QProxyStyle` (Breeze instead when it is installed; the Hyprnux image has no Breeze) | drawing and metrics of the families below, translucent top-levels, and a runtime Kirigami color scheme |
| Qt 5 Widgets | the same | the same families and translucent top-levels, without the Qt Quick glass |

libadwaita ships every six months and ignores themes, so a full override breaks; a bounded layer survives. GTK 3 is frozen, so a full theme is a stable asset. The Qt style API is stable, and the base style's long tail (Fusion on the Hyprnux image, Breeze where it is installed) keeps the rest whole.

There are no per-app selectors: a rule that only works for one app is a maintenance debt, and a family that cannot be styled generically stays inherited. Two bounded exceptions exist. `hyprnux-gtk-theme/src/gtk3/_default-apps.scss` styles Nemo, the one app Hyprnux installs, and every rule there is harmless if the app changes. The Qt style has one KDE-framework class check, `KItemListContainer` (the item view of Dolphin and other KDE file views).

## What is the values file?

Nothing is hard-coded in the theme or the style. `hyprnux-desktop-sync` resolves `appearance.json`, the palette and the day or night mode as `hyprnux-ui` does, and writes one values file per toolkit from a single model. Both packages ship the same built-in defaults, so they look right with no values file. The defaults are `hyprnux-gtk-theme/values/defaults.json`, written by `hyprnux-desktop-sync --theme-values`, with an identical copy in `hyprnux-qt-style/src/defaults.json` (embedded as a Qt resource). `hyprnux-gtk-theme/tools/sync-defaults.py` writes both, and `--check` fails when either is stale.

Colors are `#RRGGBBAA`; lengths are px with the roundness already applied:

```json
{
  "version": 1,
  "glass": true,
  "reduceMotion": false,
  "secondaryButton": "flat",
  "windowTitle": false,
  "mode": null,
  "systemMode": "dark",
  "exceptions": [],
  "radii": { "small": 8, "medium": 12, "large": 16 },
  "colors": {
    "dark":  { "accent": "", "accentStrong": "", "accentGlyphFill": "", "accentContainer": "", "onAccent": "",
               "textPrimary": "", "textSecondary": "", "textTertiary": "", "textDisabled": "",
               "borderSubtle": "", "borderEmphasis": "", "borderFocus": "",
               "hover": "", "pressed": "", "toggleOff": "",
               "success": "", "warning": "", "danger": "",
               "surfaceBase": "", "surfaceThin": "", "surfaceRegular": "", "surfaceThick": "",
               "surfacePopup": "",
               "chromeClose": "", "chromeFloat": "", "chromeFullscreen": "", "chromeIdle": "",
               "controlsIdle": "", "controlsHandle": "" },
    "light": { "same keys": "" }
  },
  "raisedButton": {
    "dark":  { "fill": "", "fillHover": "", "fillPressed": "", "fillDisabled": "", "edge": "",
               "shadow": "", "shadowPressed": "",
               "shadowOffsetY": 2, "shadowOffsetYPressed": 1, "shadowBlur": 8 },
    "light": { "same keys": "" }
  }
}
```

| Key | Meaning |
|-----|---------|
| `glass` | True: the `surface*` keys carry the glass tint at each tier's alpha. False: the opaque floors (Base 1.0, Thin .72/.82, Regular .86/.90, Thick .94/.95, dark/light). In Qt it also decides whether top-levels get an alpha buffer. `surfacePopup` is always opaque. |
| `reduceMotion` | True makes Qt widget transitions instant (`SH_Widget_Animation_Duration` 0) and turns Qt's UI effects off; busy indicators keep moving. GTK gets `gtk-enable-animations=false` in `settings.ini` and gsettings. |
| `secondaryButton` | `"flat"` or `"raised"`: how buttons with a label (not suggested, destructive or flat) are drawn. The `appearance.json` style `"glass"` is written `"raised"`: outside `hyprnux-ui` no button gets the compositor's glass. A file without the key means `"flat"`. |
| `windowTitle` | False adds a rule to both `hyprnux.css` files that hides the title of the bar GTK draws itself on a window without a header bar (`.titlebar.default-decoration .title`). It is only in the generated files, never in the built-in defaults, so a file that shows the title always wins. |
| `raisedButton` | Every state of the raised button, resolved as `hyprnux-ui` draws it, used only under `"raised"`. GTK 4 and libadwaita read `--hx-secondary-*`; GTK 3 reads `@define-color hx_<mode>_secondary_*` with the shadow lengths baked at build time; Qt draws a pill whose shadow lies outside it. |
| `mode` | `null` follows the system color scheme; `"dark"` or `"light"` pins it, and the pin wins over `systemMode`. |
| `systemMode` | The desktop's light or dark mode as `hyprnux-desktop-sync` resolved it, `"dark"` or `"light"`. The generator always writes it; the built-in defaults have no such key. The Qt 5 style follows it, because Qt 5 has no `QStyleHints::colorScheme`; a file without it counts as dark. The Qt 6 style follows the system color scheme instead, and leaves this key out of its change check, so a switch repaints a Qt 6 app once, not twice. |
| `exceptions` | Qt app ids (lower-case `applicationName()`, desktop file name or argv[0] basename) whose top-levels stay opaque. VLC (`vlc`) stays opaque without being listed: the style checks its own short list before this one, in Qt 5 and Qt 6 alike. |
| `accentGlyphFill` | The fill of checkbox-on and switch-on: the accent, darkened only until it has 3:1 against white. A file that lacks it falls back to `accentStrong`. |
| `controlsIdle`, `controlsHandle` | The window controls' style as two colors: the dots at rest, and the handle's bar. They follow the `windowControlsStyle` setting, so a consumer that caches values per theme must re-read them when it changes. |

The files written per toolkit:

| File | Consumer | Content |
|------|----------|---------|
| `$XDG_CONFIG_HOME/gtk-4.0/hyprnux.css` | GTK 4, libadwaita | `:root { --hx-* }` with the light values, then the dark values under `@media (prefers-color-scheme: dark)`, plus `--hx-radius-{small,medium,large}`. Names are the kebab-case keys prefixed `--hx-`. The user's `gtk.css` imports it, then the layer `hyprnux-layer.css` of the installed theme, because libadwaita apps ignore the theme. |
| `$XDG_CONFIG_HOME/gtk-3.0/hyprnux.css` | GTK 3 | `@define-color hx_dark_<key>` and `hx_light_<key>`, both modes in one file: GTK 3 has no media queries, and its dark theme reads `hx_dark_*`, its light theme `hx_light_*`. |
| `$XDG_STATE_HOME/hyprnux/qt-style.json` | the Qt style | the JSON above, watched with `QFileSystemWatcher` and applied live |
| `$XDG_RUNTIME_DIR/hyprnux-qt-style/kirigami-<hash>.colors` | Kirigami in a glass Qt app | written by the Qt style itself: the same scheme with the Window, View and Header backgrounds kept translucent, which `kdeglobals` cannot be because every KDE app reads it. The style points the app property `KDE_COLOR_SCHEME_PATH` at it. |

GTK colors are written as `rgba()`, because GTK 3 CSS cannot parse `#RRGGBBAA`. `tools/write-values.py` in the GTK theme package is the Python reference implementation of what the Rust generator writes. `tools/write-kdeglobals.py` in the Qt style package is a manual tool: the generator does not write `kdeglobals` or the `.colors` schemes.

## How do Qt apps pick the theme up?

On the Hyprnux image the session sets `QT_QPA_PLATFORMTHEME=gtk3` and `QT_STYLE_OVERRIDE=hyprnux`. There is no KDE platform theme (`plasma-integration`), no Breeze and no `kconfig` in the image, so nothing reads `kdeglobals` and the Qt style falls back to Fusion as its base. Nothing writes it either: `hyprnux-desktop-sync` generates no `kdeglobals`, `kcminputrc` or `.colors` file, neither in the user's config nor in `/etc/xdg`.

- Fonts, the icon theme and the cursor come from the GTK settings (`settings.ini` and gsettings) that `hyprnux-desktop-sync` writes.
- The palette comes from the Qt style and its values file. Qt 6 apps follow dark or light through the desktop portal; Qt 5 apps follow `systemMode` in the values file.
- Qt 5 apps run on X11, through Xwayland: the image has no `qt5-wayland`, and `QT_QPA_PLATFORM` is `wayland;xcb`. Their text size follows the X11 scale below.
- `XDG_MENU_PREFIX` is not set: no program in the image reads an `applications.menu` file.
- A KDE app installed later keeps whatever KDE settings the user has. The Qt style takes the palette back from its values file (see its README), and `tools/write-kdeglobals.py` can write the Hyprnux colors into `kdeglobals` by hand.

GTK stores its font size in points with a fraction (`DM Sans, 10.5`). Under `gtk3`, Qt reads that size as whole points, so 10.5 pt becomes 10 pt: `qgtk3interface.cpp` (Qt 6.12) divides the Pango size as integers. Nothing in Hyprnux corrects it. The shell is unaffected, because it sizes its text in pixels.

## How are X11 apps scaled?

Hyprnux sets `xwayland.force_zero_scaling = true`, so Hyprland does not stretch X11 apps: they draw at the screen's real pixels, sharp but small on a scaled screen. To size them, `hyprnux-desktop-sync` sets `Xft.dpi` in the X resource database, which X11 apps read for their text size.

- The value is 96 times the largest scale among the enabled screens: 192 when one screen is at 2.0, 120 at 1.25.
- When a user sets `force_zero_scaling` back to false, Hyprland scales X11 apps itself, and the value is 96, so they are not scaled twice.
- The shell reads the scales (`hyprctl -j monitors`) and that option (`hyprctl -j getoption xwayland:force_zero_scaling`) before each pass, and passes them to the generator on stdin (`x11Scale`, `screenScales`, `xwaylandZeroScaling`). The generator answers with an op of kind `xrdb`, target `xwayland`.
- The shell applies it with `xrdb -nocpp -merge`. The database lives in the running Xwayland, not in a file, so the shell merges the value again on every pass, at its start and on each screen change Hyprland reports. No timer is involved.
- Before the first change, the shell keeps the previous `Xft.dpi`. Turning the setting off puts that value back, or drops only the `Xft.dpi` line when there was none. Other X resources are never touched.
- With no `DISPLAY` (no Xwayland), nothing is applied or undone. Without `xrdb` (package `xorg-xrdb`, which `hyprnux-desktop-sync` depends on), the shell logs one warning and goes on.

The setting is in Settings, Theme, Other apps, What gets applied: `desktopSync.x11Scale` is `auto` (the default, the rule above), `fixed` (96 times `desktopSync.x11ScaleValue`, 1.0 to 3.0 in steps of 0.25) or `off`.

## Which tokens does it use?

Values come from `hyprnux-ui/src/tokens/` and `hyprnux-ui/src/internal/materials.rs`; the numbers here are the defaults.

- **Radii** at roundness `f` (clamped 0 to 1.5): small `8·f`, medium `12·f`, large `16·f`, pill 999.
- **Heights**: control and input 32, button 36 (small 28), title bar 40, sidebar 240 wide.
- **Selection pill**: `accent_container` (accent at 18%), radius medium, primary text.
- **Derived values**: the Thick border is the 50% mix of `border_subtle` and `border_emphasis`; the menu highlight is `text_primary` at 10%; text selection is accent at 30%.
- **Tint**: `HyprnuxTheme::default_background_tint(dark)` unless the user set one.

## How are surfaces layered?

Every tier is a translucent tint over compositor glass, and separation comes from density, not from opaque fills.

| Surface | Tier | GTK | Qt |
|---------|------|-----|----|
| Window background | Base | `window.background`, `.background` | top-level `PE_Widget` and `QPalette::Window` alpha |
| Header bar, toolbar | Thin, no border | `headerbar`, `toolbar` | `QToolBar`, `QMenuBar`, `QDockWidget` |
| Sidebar | Thin plus a flat black tint (8% dark, 6% light) | `.sidebar`, `.navigation-sidebar`, `placessidebar`, `.sidebar-pane` | KDE Places panel and docks hosting a sidebar view |
| Content views, grouped lists | Regular, radius medium, 1px `border_subtle` | `.view`, `treeview`, `iconview`, `list.boxed-list`, framed `scrolledwindow` | framed `QAbstractScrollArea` viewports |
| Plain cards | Regular, radius medium, no border | `.card` | none |
| Dialogs | Thick, radius large, shadow `0 16px 48px` black 40%, padding 24 | `dialog`, `messagedialog`, `dialog.floating sheet` | `QDialog` top-levels |
| Menus, popovers, tooltips | opaque, radius medium (tooltips small) | `menu`, `popover > contents`, `tooltip` | `QMenu`, `QComboBox` popup, `QToolTip` |

Popups are opaque on purpose: hyprglass does not glass popups, and a translucent popup without blur shows the app's own content through it. An excluded app keeps the same tints; hyprglass paints an opaque material behind it.

## Which controls does it draw?

Keyboard focus is a 2px `border_focus` ring with a 2px gap, outside the control, at its radius plus 4. Text entries and spin frames have no ring: their border turns `border_focus` and grows to 2px inside. GTK uses `outline` (a box-shadow ring on GTK 3 entries, spin buttons and switches); Qt draws it in `CE_FocusFrame` and `PE_FrameFocusRect`. GTK transitions are 150 ms ease-out on background, color and box-shadow, and none under reduce motion.

| Family | Look |
|--------|------|
| Buttons | Radius medium. The default button has a Regular fill and a 1px `border_subtle` that becomes `border_emphasis` on hover and press. Suggested and destructive buttons fill with `accent_strong` or danger and use `on_accent` text. Flat buttons are transparent with hover and pressed overlays. 14px Medium label. |
| Entries, spin boxes, search | Height 32, radius medium, `surface_thick` fill, 1px `border_subtle`. Selection is accent at 30%, the placeholder `text_disabled`, an invalid entry a danger border. A spin box is one frame with 32px steppers; Qt lays it out `[-] value [+]`, GTK 3 keeps its own order. |
| Check boxes, radios | 18px, transparent when off with a 1.5px border; on, an accent fill (`accentGlyphFill`) and a white mark. Radios are circles with a 9px accent dot. |
| Switches | 40x20 pill, no border: `toggle_track_off` off, accent on, a 12px white knob. |
| Sliders, progress | A 4px pill rail, the empty part `hover_overlay`, the filled part accent; a 16px white knob. Progress bars are 6px pills. |
| Combo boxes | Drawn like an entry, with a trailing chevron in `text_disabled`; the popup is a menu. |
| Tabs, segmented controls | A row of touching medium-radius buttons: the selected one is a solid `accent_strong` button, the others ghost buttons. |
| Menus, popovers | Opaque Thick color, radius medium, 1px `border_subtle`, shadow `0 6px 20px` (black 28% dark, 16% light) where the toolkit can paint it. Rows have a 32px pitch with a 28px highlight pill of `text_primary` at 10%. |
| List, tree, sidebar selection | A selected row is an `accent_container` pill with primary text; hover and pressed use the overlays. Sidebar items are 32px high, 12px inset. Kirigami delegates draw the solid selection fill instead. |
| Scrollbars | Always visible, no arrows, no track: a 6px pill thumb in a 10px lane. |
| Tooltips | Opaque Thick color, radius small, 1px Thick border, 12px `text_tertiary` text. |
| Table headers | Flat, `text_secondary`, 1px `border_subtle` separators. |
| Window controls | In GTK client-side header bars: maximize and close (Hyprland has no minimize), close outermost, as 16px circles at `controlsIdle`. The Handle style hides the dots in GTK 4 behind a 36x5 bar until the group is hovered; GTK 3 keeps half-visible dots. Qt apps get no decorations under Hyprland. `gtk-decoration-layout` carries the layout. |

Everything else (MDI areas, dock title bars, tool boxes, calendars, dials, color wheels, rulers) is inherited from adw-gtk3 or the Qt base style (Fusion, or Breeze when installed) and recolored by the generated palette.

## Where is the code?

`hyprnux-gtk-theme/`:

- `upstream/` is adw-gtk3's `src/`, untouched, at the commit named in `UPSTREAM.md` (LGPL-2.1, license and attribution kept);
- `src/gtk3/` holds the entry files, `_theme.scss`, `_named-colors.scss`, `_hx.scss`, one partial per control-family group and `_default-apps.scss`;
- `src/gtk4/` holds `gtk.css` and `hyprnux-layer.css`, plain CSS over `var(--hx-*)`, one section per family; the layer is the libadwaita layer too;
- `meson.build` builds and installs the themes `Hyprnux` and `Hyprnux-dark` (gtk-3.0 and gtk-4.0) with meson and sass;
- `values/`, `tools/` and `gallery/` hold the defaults, the generators and checks, and the test galleries.

`hyprnux-qt-style/` is CMake and Qt Widgets, plugin key `hyprnux`, built for Qt 6 by default and for Qt 5 with `-DHYPRNUX_QT_MAJOR=5`. Hyprnux's packaging tooling (not part of this repository) builds both from one recipe (`PKGBUILD`) in the hyprnux-packages repository: `hyprnux-qt-style` (`/usr/lib/qt6/plugins/styles/hyprnux.so`), which `hyprnux-desktop` pulls, and `hyprnux-qt5-style` (`/usr/lib/qt/plugins/styles/hyprnux.so`, needs only `qt5-base`), which nothing pulls and the installer image does not carry. The Qt 5 build compiles `src/quick-off.cpp` in place of `src/quick.cpp`, so it has no Qt Quick glass. `HyprnuxStyle` is a `QProxyStyle` over Breeze (Fusion when Breeze is missing, as on the Hyprnux image) that sets the palette itself, so it works under any platform theme, and makes top-levels translucent in `polish()` (never popups, tooltips or exception apps). `src/families/` has one module per control-family group, and `src/config.cpp` loads the values with the file watch. The style keeps VLC opaque through a built-in list in `Config::isException()`, checked before the configured `exceptions`.

`hyprnux-desktop-sync` selects the theme (`Hyprnux` or `Hyprnux-dark`), writes the values files, imports the libadwaita layer and gives the shell the X11 scale (the `xrdb` op). The values files and the import come from its `colors` target, on by default: switched off, libadwaita apps keep Adwaita, and the GTK theme and the Qt style draw their built-in defaults.

## How is it checked?

- **Galleries**: `gallery/gtk3-gallery.py`, `gtk4-gallery.py` (with `--adw` for libadwaita) and the Qt `gallery/qt-gallery.py` show every family in every state; the real apps Nemo, File Roller and Dolphin are the reference.
- **Tests**: `meson test -C build` for the GTK theme and each package's `tests/run-tests.sh`, which needs Docker, network access and a checkout of the hyprnux-packages repository named by `HYPRNUX_PACKAGES_DIR`, and is skipped without it; the Qt style's `check()` loads the style once with Qt 6 and once with Qt 5, and its `tests/run-tests.sh` installs and checks both packages. The offscreen check (`tools/offscreen-check.sh`) and the Qt gallery are Qt 6 only.
- **Matrix**: dark and light, glass on and off, next to the `hyprnux-ui` showcase in the same conditions.
- **libadwaita**: re-run the libadwaita gallery on every release. A family that broke is fixed or dropped from the layer (inherited again), never patched per app.

## What are the known limits?

- GTK 3 tree rows and libadwaita boxed-list rows keep full-row selection: they cannot be inset into a pill.
- GTK 3 has no `var()`, so its radii are baked at roundness 1.0. For another roundness, `hyprnux-desktop-sync` appends to `gtk-3.0/hyprnux.css` every radius rule of the compiled theme at the chosen radii (`hyprnux-desktop-sync/src/gtk3-radius-layer.css`, made by `hyprnux-gtk-theme/tools/gen-radius-layer.py`, kept current by a meson test). A GTK 3 app shows the new corners once relaunched. That file outranks the theme and an app's own stylesheet alike, so while the roundness is not 1.0, a radius an app sets on a widget the theme also rounds gives way to the theme's.
- Qt menus have a 1px edge instead of the outer shadow: a Wayland `xdg_popup` cannot grow a shadow margin.
- Qt glass on or off applies to windows opened afterwards: an existing native window cannot change its alpha buffer.
- Qt 5 apps get no Qt Quick glass: the Qt 5 build has no Qt Quick part, so only their widgets are drawn by the style.
- Qt 5 apps switch light or dark once `hyprnux-desktop-sync` rewrites the values file, not through the portal. With the `theme` target off and `colors` on, Qt 5 apps follow the shell while Qt 6 apps follow the portal.
- VLC stays opaque by default, whatever the `exceptions` list says.
- X11 apps get one `Xft.dpi` for all screens. On a screen with a smaller scale than the largest, Hyprland reduces them.
- The X11 scale sizes text. The cursor in X11 apps is not scaled, and an app that sizes the rest of its window in pixels (GTK 3 under X11, for example) keeps small widgets.
- If Xwayland restarts during a session, it loses `Xft.dpi` until the next screen change or shell start: no event tells the shell.
- libadwaita apps follow light and dark live (the portal's `color-scheme`); a changed accent or other value in `hyprnux.css` shows once the app is relaunched.
- Reduce motion reaches GTK and Qt apps only through the settings the generator writes; apps that draw their own animations keep them.
- GIMP 3 draws with its own dark theme by default. `hyprnux-gtk-theme` installs a drop-in (`/usr/share/hyprnux/hyprland.d/hyprnux-gtk-theme.lua`) that sets `GIMP3_SYSCONFDIR` for the session to `/usr/share/hyprnux/gimp/3.0`, whose `gimprc` picks the "System" theme and the system color scheme, so the Hyprnux GTK theme draws everything and follows the desktop's light and dark. A choice made under Preferences, Interface, Theme still wins. GIMP then no longer reads `/etc/gimp/3.0/gimprc`; an administrator's changes go in the `gimprc` of that folder. Like libadwaita, GIMP follows light and dark live and shows a changed accent once relaunched.
- Electron apps draw with their own colors. Postman follows light and dark live through the portal; Slack and Discord keep their own colors, at least on their sign-in screens. None of them uses the Hyprnux accent.
- Code (Code - OSS, Code, VSCodium) follows light and dark live because `hyprnux-desktop-sync` adds `"window.autoDetectColorScheme": true` to its `User/settings.json`, only when the user set neither that key nor a `workbench.colorTheme`, and only in the folder of a Code the user has started. A key already there is never touched. To undo it, turn off "Code light or dark mode" in Settings, Theme, Other apps, What gets applied (the key it added goes away), or set the key yourself. Code keeps its own colors and does not use the Hyprnux accent.
- When Code's `settings.json` already has a `workbench.colorTheme`, `hyprnux-desktop-sync` writes nothing there: a theme you chose is never replaced. To have Code follow light and dark, tick "Auto Detect Color Scheme" in Code's settings; Code then switches between its preferred light and dark themes.
- GTK 3 apps follow light and dark live through the theme name (`Hyprnux` or `Hyprnux-dark`). Their `gtk-application-prefer-dark-theme` is always `false`: GTK 3 reads it once, at launch, so a `true` kept a dark variant after a switch to light.
- A GTK 4 app without libadwaita (pavucontrol, for example) that is already open follows a light or dark switch only in part: some colors change, its background does not. It shows the right mode once relaunched. GTK 4 reads the theme name only at launch, through the portal and GSettings alike.
