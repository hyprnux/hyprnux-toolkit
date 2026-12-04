global <const> *
-- Hyprnux GTK theme, GIMP 3: GIMP reads its system defaults from this package's folder, whose
-- "System" theme lets the Hyprnux GTK theme draw it with the desktop's light/dark. Installed as
-- /usr/share/hyprnux/hyprland.d/40-hyprnux-gtk-theme.lua, so only while the package is; the session
-- start exports it to systemd and D-Bus activation. The folder takes the place of /etc/gimp/3.0
-- for GIMP; a choice made in GIMP's Preferences still wins.
hl.env("GIMP3_SYSCONFDIR", "/usr/share/hyprnux/gimp/3.0")
