---
title: Appearance configuration
audience: author
---

# Appearance configuration

The desktop appearance is one JSON file, `appearance.json`, read in layers. Settings writes your layer; you can write it by hand. Apps and tools read the same layers, so a change in one place reaches all of them.

## Files

| Path | Role |
|------|------|
| `~/.config/hyprnux/appearance.json` | Your layer. Settings writes one key at a time. |
| `/etc/hyprnux/appearance.json` | The layer for every account on the computer. Settings writes it only when you save an elevated control. |
| `/usr/share/hyprnux/appearance.json` | What the installed system ships, when present. |
| `~/.local/state/hyprnux/palette.json` | The colors built from the wallpaper, written by `hyprnux-palette`. Not a preference: do not edit it. |
| `~/.config/hyprnux-shell/config.json` | The shell's own settings. Its `designSystem` keys are read as a fallback below the two `appearance.json` files. |

`$XDG_CONFIG_HOME` and `$XDG_STATE_HOME` replace `~/.config` and `~/.local/state` when set. Without a home folder, only the system layers and the defaults apply.

## Layers

From the highest to the lowest, the first layer that mentions a key wins:

1. `~/.config/hyprnux/appearance.json`
2. `~/.config/hyprnux-shell/config.json`, keys under `designSystem`
3. `/etc/hyprnux/appearance.json`
4. `/etc/hyprnux-shell/config.json`, keys under `designSystem`
5. The defaults: the file the package ships, completed by `/usr/share/hyprnux/appearance.json`.

Layers merge key by key, deeply: a file that sets only `background.preset` leaves every other key to the layers below. An array replaces the whole array.

A `null` in your own file means "not set here": the key falls to the system layer or the default, and the shell's fallback is skipped. This is how **Reset** works in Settings.

A missing file, a missing key or a malformed file never stops anything. A value that cannot be read falls back to its default, for that key only, and a warning goes to the error output. Out-of-range numbers are clamped.

## Keys

| Key | Default | Effect |
|-----|---------|--------|
| `theme` | `"system"` | `"dark"`, `"light"` or `"system"` (switches by itself, see `themeSchedule`). |
| `themeSchedule.mode` | `"daynight"` | `"daynight"` (sunrise and sunset) or `"customTimes"`. Read only with `theme` `"system"`. |
| `themeSchedule.location` | `"auto"` | `"auto"` (from the time zone) or `"manual"`. |
| `themeSchedule.lat`, `themeSchedule.lon` | not set | Degrees, -90 to 90 and -180 to 180. Used with `"manual"`; both are needed and in range, else the time zone is used. |
| `themeSchedule.customStart` | `"19:00"` | When dark starts, with `"customTimes"`. |
| `themeSchedule.customEnd` | `"07:00"` | When light starts, with `"customTimes"`. |
| `accentColor` | `"#4D8FEB"` | `#rrggbb`. Unset or unreadable: the built-in accent. |
| `colorScheme.source` | `"accent"` | `"accent"` or `"wallpaper"`. |
| `colorScheme.variant` | `"tonalSpot"` | With `"wallpaper"`: `"tonalSpot"`, `"vibrant"`, `"expressive"`, `"fidelity"`, `"content"`, `"fruitSalad"`, `"rainbow"`, `"neutral"` or `"monochrome"`. |
| `background.mode` | `"liquidPreset"` | `"liquidPreset"` or `"custom"` (a solid color). |
| `background.preset` | `"regular"` | With `"liquidPreset"`: `"transparent"`, `"clear"`, `"regular"` or `"frosted"`. |
| `background.color` | follows the theme | With `"custom"`: `#rrggbb`. |
| `background.alpha` | `1.0` | With `"custom"`: `0.0` to `1.0`. Settings offers `0.4` to `1.0`. |
| `increaseContrast` | `false` | More contrast and solid backgrounds. |
| `reduceTransparency` | `false` | Solid glass. |
| `reduceMotion` | `false` | No animations. |
| `textLegibility` | `"standard"` | `"standard"`, `"enhanced"` or `"maximum"`: how dark the muted text is in light mode. |
| `roundness` | `1.0` | `0.0` to `1.5`. |
| `windowControls` | `"auto"` | `"always"`, `"auto"` or `"hidden"`. |
| `windowControlsStyle` | `"handle"` | `"handle"`, `"dots"`, `"menu"` or `"none"`. |
| `windowControlsSide` | `"center"` | `"left"`, `"center"` or `"right"`. |
| `showWindowTitle` | `false` | Hyprnux apps only. |
| `showAppMenus` | `false` | `true` also keeps menus in the window; `false` shows them only in the bar. |
| `secondaryButtonStyle` | `"flat"` | `"flat"`, `"raised"` or `"glass"`. |
| `navigationStyle` | `"sidebar"` | `"sidebar"` or `"rail"`. |
| `shellComposition` | `"flush"` | `"flush"`, `"card"` or `"panels"`. |
| `superKeyStyle` | `"hyprnux"` | `"text"`, `"command"`, `"hyprnux"`, `"tux"` or `"windowGlyph"`. |
| `fontFamily` | `"DM Sans"` | The interface font. |
| `fontFamilyMono` | `"JetBrains Mono"` | The fixed-width font. |
| `fontFamilySmall`, `fontFamilyMenu`, `fontFamilyWindowTitle` | `""` | A font, or empty for the interface font. |
| `textScale` | `1.0` | `0.9` to `2.0`. Settings offers `0.9`, `1.0`, `1.25` and `1.5`. |
| `fontSizes.body` | `14` | 10 to 24, whole points. |
| `fontSizes.caption` | `12` | 9 to 18. |
| `fontSizes.heading` | `16` | 12 to 32. |
| `fontSizes.mono` | `13` | 9 to 24. |
| `fontSizes.menu` | `14` | 10 to 24. |
| `fontSizes.windowTitle` | `16` | 10 to 32. |
| `glass.default` | not set | The default glass style: one of the included styles (`"frosted"`, `"clear"`, `"solid"`, `"high_contrast"`, `"subtle"`, `"glass"`, `"pomme"`, `"hyprnux-terminal"`) or one of yours. Not set, or an unknown name: each area keeps its own Hyprnux glass. It cannot hold an area's own Hyprnux look. |
| `glass.slots.apps`, `glass.slots.shell`, `glass.slots.small` | not set | A style for app windows, for the bar and panels, and for dialogs and glass buttons. Not set: the area follows `glass.default`. Each may hold the area's own Hyprnux look (`"hyprnux-apps"`, `"hyprnux-shell"`, `"hyprnux-small"`) to keep the original glass whatever the default is. |
| `glass.apps` | `{}` | App id to style name, over the area key. May hold `"hyprnux-apps"`. |
| `glass.layers` | `{}` | Shell surface to style name, keyed by its namespace, for example `"quickshell:bar"`, over the area key. May hold `"hyprnux-shell"` or `"hyprnux-small"`. A key cannot contain a dot. |
| `glass.looks` | `{}` | Your own styles, by name. A name that matches an included style overrides it field by field. Menus have a fixed look that no key changes. |
| `iconTheme`, `cursorTheme`, `cursorSize` | `"Hatter"`, `"Hyprnux"`, `24` | Set by the **Appearance** page; read by the apps that take icons and cursor from Hyprnux. |

A `glass` section written in the older shape (`preset`, `presets`, `materials`) is still read, and Settings rewrites it in the shape above on its first write.

Unknown keys are ignored. Settings keeps a few related options in the shell's own `config.json`, not in `appearance.json`: `appearance.roundWindows`, `appearance.adaptiveContrast`, `appearance.panelReadability`, `appearance.motion.*`, `hyprglass.*` and `desktopSync.*`.

## Examples

Dark theme, a green accent and rounder corners:

```json
{
  "theme": "dark",
  "accentColor": "#4DC77A",
  "roundness": 1.25
}
```

Switch by custom times, light from 08:00 and dark from 20:30:

```json
{
  "theme": "system",
  "themeSchedule": {
    "mode": "customTimes",
    "customStart": "20:30",
    "customEnd": "08:00"
  }
}
```

Colors from the wallpaper, and a solid, half-transparent glass tint:

```json
{
  "colorScheme": { "source": "wallpaper", "variant": "vibrant" },
  "background": { "mode": "custom", "color": "#141424", "alpha": 0.8 }
}
```

A different glass style for the whole desktop, and for the bar:

```json
{
  "glass": {
    "default": "clear",
    "layers": { "quickshell:bar": "frosted" }
  }
}
```

Frosted glass everywhere, except the bar, which keeps its original glass:

```json
{
  "glass": {
    "default": "frosted",
    "slots": { "shell": "hyprnux-shell" }
  }
}
```

Go back to the default accent without touching the rest:

```json
{
  "accentColor": null
}
```

## How other tools follow it

- Hyprnux apps and the shell watch the files and re-read them when one changes.
- Other apps get the values through the "Apply to other apps too" setting, which writes their own settings files. See [Behavior](4-behaviour.md#other-apps).
- A tool that computes the same accent colors as Hyprnux can check itself against `accent-vectors.json` (next to these pages in the source): cases of the contrast adjustment applied to the accent, to be matched within a tolerance of 0.0005 on colors from 0 to 1.
