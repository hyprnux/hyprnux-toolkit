---
title: Appearance behavior
audience: user
---

# Appearance behavior

What happens after you change the appearance, and what follows what.

## A change applies at once

When you change a setting in Settings, the bar, panels and Hyprnux apps that are open update by themselves. You do not restart anything. The same goes for a change made by hand in the settings file: the apps watch the files and re-read them.

A change to the wallpaper updates the colors too, when **Color source** is **From wallpaper**.

## Light and dark

With **Mode** set to **Auto**, the desktop switches at sunset and sunrise, or at the times you set under **Custom times**. It also switches again when the computer's time zone changes.

A **Solid color** glass tint that covers at least half of what is behind the text (opacity 50% or more) decides the mode by itself, so that the text stays readable on it.

## What follows the accent

The accent colors buttons, switches and highlights in the bar, panels and Hyprnux apps. It is adjusted separately for light and dark so that text on it stays readable. With **Color source** set to **From wallpaper**, the accent and the other colors come from the picture instead, in the **Palette style** you chose. If the wallpaper colors cannot be read, the **Color** you picked is used.

## Transparency, contrast and motion

- **Reduce transparency** makes the glass solid, whatever the transparency level. **Increase contrast** also gives the bar, panels, menus and notifications solid backgrounds.
- **Reduce motion** turns animations off.
- **Readable text on any background** lets the bar, panels, menus and notifications adapt to what is behind them. **Panel readability** sets how far.

## Other apps

Apps that Hyprnux did not make follow while **Apply to other apps too** is on (advanced settings, **Theme**, **Other apps**). It is on by default for an account that never changed it, and so are all the parts in **What gets applied** except the accent of Zen Browser. A part you turn off stays off.

Turning **Apply to other apps too** off gives those apps their old settings back. **Apply to every account** makes the choice the default for every account on the computer; its own page lists the parts it writes (fonts, light or dark mode, icons, cursor, window buttons and corners, colors and accent), and each person can still change it for themselves.

How an app looks still depends on the app: one that ignores the desktop settings keeps its own look.

## Reset

A reset in Settings removes your value for that setting, so it falls back to the computer-wide value, then to the default. It does not copy the default into your file.

## Edge cases

| Situation | What happens |
|-----------|--------------|
| A value is out of range | It is brought back into range: roundness to 0 to 1.5, text size to 0.9 to 2, font sizes to their allowed ranges. |
| A setting has a value that cannot be read | That setting uses its default; the others still apply. |
| The settings file is missing | Every default applies. |
| A glass style name is unknown | The default style, **Hyprnux**, is used. |
| Manual location is missing a latitude or a longitude | The location is taken from the time zone. |
| The glass plugin is not loaded | The **Glass effects** page says so, and the blur is missing. |
| Another app does not change | Check that **Apply to other apps too** is on and the part is ticked. |
