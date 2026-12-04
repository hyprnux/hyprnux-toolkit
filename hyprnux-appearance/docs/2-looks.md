---
title: Looks
audience: user
---

# Looks

Every choice, as Settings shows it, with its default. A value you never set keeps its default.

## Light or dark

**Theme** page, section **Light or dark**.

| Setting | Values | Default |
|---------|--------|---------|
| **Mode** | **Light**, **Dark**, **Auto** | **Auto** |
| **When to switch** (with **Auto**) | **Day and night**, **Custom times** | **Day and night** |
| **Your location** (with **Day and night**) | **Time zone**, **Manual** | **Time zone** |
| **Latitude** (with **Manual**) | -90 to 90 | not set |
| **Longitude** (with **Manual**) | -180 to 180 | not set |
| **Dark from** (with **Custom times**) | a time, in steps of 15 minutes | 19:00 |
| **Light from** (with **Custom times**) | a time, in steps of 15 minutes | 07:00 |

**Time zone** estimates where you are from the computer's time zone. With **Manual**, sunrise and sunset come from your latitude and longitude.

## Accent color

**Theme** page, section **Accent color**.

| Setting | Values | Default |
|---------|--------|---------|
| **Color source** | **Custom**, **From wallpaper** | **Custom** |
| **Color** (with **Custom**) | any color; six ready-made swatches | `#4D8FEB` |
| **Palette style** (with **From wallpaper**) | see below | **Tonal** |

The six swatches are `#4D8FEB`, `#4DC77A`, `#EBB833`, `#EB5252`, `#9B59B6` and `#E67E22`.

With **From wallpaper**, the colors are built from your picture, from the most neutral to the most vivid style. The nine styles are **Tonal**, **Vibrant**, **Expressive**, **Faithful**, **Content**, **Fruit salad**, **Rainbow**, **Neutral** and **Monochrome**.

## Glass and transparency

**Theme** page, section **Transparency**.

| Setting | Values | Default |
|---------|--------|---------|
| **Transparency level** | **Highest**, **High**, **Standard**, **Low** | **Low** |
| **Glass tint** (advanced) | **From the theme**, **Solid color** | **From the theme** |
| **Solid color** (advanced, with **Solid color**) | any color | follows light or dark |
| **Solid color opacity** (advanced, with **Solid color**) | 40% to 100% | 100% |

**Highest** also removes the blur. **Transparency level** has no effect with a solid color, and **Reduce transparency** makes a solid color fully opaque.

## Glass style

**Glass effects** page.

| Setting | Where | Values | Default |
|---------|-------|--------|---------|
| **Default style** | section **General** | **Hyprnux**, or one of the styles below | **Hyprnux** |
| **App windows** | section **Style by area** | **Default (…)**, **Hyprnux (original)**, or a style | **Default (…)** |
| **Bar and panels** | section **Style by area** | **Default (…)**, **Hyprnux (original)**, or a style | **Default (…)** |
| **Dialogs and buttons** | section **Style by area** | **Default (…)**, **Hyprnux (original)**, or a style | **Default (…)** |
| **Style per app** | its own section | **Same as app windows (…)**, **Hyprnux (original)**, or a style, for each app you add | **Same as app windows (…)** |

**Default style** is used wherever you haven't picked another style. With **Hyprnux**, windows, the bar and dialogs each keep their original glass. **Default (…)** follows the default style and names it; **Hyprnux (original)** keeps that area's original Hyprnux glass, whatever the default style is. **App windows** covers every app's windows except the apps set in **Style per app**; **Bar and panels** covers the bar, the bar menus, the launcher and notifications; **Dialogs and buttons** covers dialogs, the password prompt, the power menu, the glass buttons inside Hyprnux app windows and the dimmed backdrop behind a dialog. Dropdown lists keep a fixed glass, always easy to read: no setting changes it. When the matching switch of **Where to use glass** is off, a line under the area says its style has no effect for now.

The styles that come with Hyprnux:

| Style | Description |
|-------|-------------|
| **Hyprnux** | The standard Hyprnux look. |
| **Frosted** | More blur, easier to read. |
| **Clear** | Thin and see-through, like real glass. |
| **Solid** | Calm surfaces, almost opaque. |
| **High contrast** | Strong tint and contrast, less blur. |
| **Subtle** | Light blur, barely any refraction. |
| **Glass** | Heavy refraction with colored edges. |
| **Pomme** | Apple-like liquid glass. |
| **Hyprnux Terminal** | The terminal's glass: light blur, dark or light with the theme. A new account's terminal (foot) uses it. |

In the advanced settings, **Styles** lists your own styles, each saying what uses it (**Used by Foot**, **Used by app windows and 2 others**), and those your administrator added under **Added by your administrator**. **New style…** starts one from **Hyprnux (windows)**, from one of the styles above or one of yours, or from nothing, and shows the description of the one picked. You can duplicate, rename, customize or delete your styles; what used a deleted style goes back to **Default**. A style is one look, adjusted separately in dark and in light: its editor starts with **Starting point** (**Settings for** dark or light, and the **Starting look**, whose change clears all your adjustments to the style, in dark and in light), then blur, refraction, color and tint, light and reflections, edges and rim, and opacity, each section with its own reset.

Also in the advanced settings: **Where to use glass** (section **General**) turns the glass on or off for app windows (**Apply these styles to app windows**), Hyprnux apps, the bar, panels and desktop elements; **Style per element** (section **Style by area**) gives a part of the shell its own style (**Bar**, **Bar menus**, **Launcher**, **Overview**, **Volume and brightness**, **Notifications**, **Notification center**, **Password prompt**, **Power menu**, **Keyboard shortcuts**), **Hyprnux (original)**, or keeps **Default (…)**, which names the style of **Bar and panels** (of **Dialogs and buttons** for the password prompt and the power menu); **Bar and panel edges** (section **General**) sets how faint shadows and edges around bars and panels take the glass (**Ignore faint shadows**, **Soft edges**).

The glass needs the glass plugin loaded in Hyprland and the Hyprnux shell; the page says so when one is missing. The blur itself is the switch **Use blur** (section **General**, default on); when off, the bar, panels and apps are solid.

## Roundness

**Appearance** page, section **Shape**.

| Setting | Values | Default |
|---------|--------|---------|
| **Corner roundness** | 0 (**Square**) to 1.5 (**Round**), in steps of 0.05 | 1 (**Default**) |
| **Also round app windows** | on, off | off |

Roundness applies to the screen frame, panels, menus, notifications and Hyprnux apps.

## Contrast and motion

**Accessibility** page.

| Setting | Values | Default |
|---------|--------|---------|
| **Increase contrast** | on, off | off |
| **Reduce transparency** | on, off | off |
| **Reduce motion** | on, off | off |
| **Readable text on any background** | on, off | on |
| **Panel readability** (advanced) | 0% to 100% | 100% |
| **Readability score** (advanced) | shown, not set: AAA, AA or too low | none |

**Increase contrast** makes text and outlines stand out and gives the bar, panels, menus and notifications solid backgrounds. **Panel readability** only applies with **Readable text on any background**.

## Fonts and text size

**Fonts** page.

| Setting | Values | Default |
|---------|--------|---------|
| **Interface font** | installed fonts | DM Sans |
| **Fixed-width font** | installed fonts | JetBrains Mono |
| **Small text font**, **Menu font**, **Window title font** | installed fonts, or **Same as interface font** | **Same as interface font** |
| **Text size** | **Small** (0.9), **Normal** (1), **Large** (1.25), **Very large** (1.5) | **Normal** |

Under **Sizes by element**, in points: **Normal text** 14 (10 to 24), **Small text** 12 (9 to 18), **Section titles** 16 (12 to 32), **Fixed-width text** 13 (9 to 24), **Menu text** 14 (10 to 24), **Window titles** 16 (10 to 32).

## Icons and cursor

**Appearance** page, section **Icons and cursor**.

| Setting | Values | Default |
|---------|--------|---------|
| **Icon theme** | installed icon themes | Hatter |
| **Cursor style** | installed cursor themes | Hyprnux |
| **Cursor size** | 16 to 64, in steps of 8 | 24 |

The icon theme matters to other apps only when they take their icons from Hyprnux.

## Window details

**Appearance** page.

| Setting | Values | Default |
|---------|--------|---------|
| **Window buttons** | **Always**, **Only when floating**, **Hidden** | **Only when floating** |
| **Button style** | **Handle**, **Dots**, **Menu**, **None** | **Handle** |
| **Button position** | **Left**, **Centered**, **Right** (only the handle can be centered) | **Centered** |
| **Show the window title** | on, off | off |
| **Show the menu bar** | on, off | off |
| **Secondary buttons** | **Flat**, **Raised**, **Glass** | **Flat** |
| **Side menu size** | **Standard**, **Compact** | **Standard** |
| **Window layout** | **Flat**, **Card**, **Panels** | **Flat** |
| **Super key** | **Word**, **⌘ Command**, **Hyprnux drop**, **Tux**, **Four squares** | **Hyprnux drop** |

Window buttons, the title and the menu bar concern Hyprnux apps only. Animations (**Bounce**, and the speed of small, standard and long animations) are in the **Animations** section of the same page.
