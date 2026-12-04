#!/bin/bash
# fontconfig/55-hyprnux-generic-families.conf against a private fontconfig: a
# conf.d with the rule, the DM Sans rule and the system's own 60-latin.conf
# (which puts Noto Sans and Noto Sans Mono first) and 49-sansserif.conf, DM
# Sans and JetBrains Mono beside stand-ins for Noto Sans, Noto Sans Mono and
# Noto Serif, and the rule (or not, with --without, which shows fontconfig's
# own files alone keep Noto first). A second config adds the real 50-user.conf
# and a person's own ~/.config/fontconfig/fonts.conf. Never reads the host's
# fonts or config, except three files of its installed fontconfig, on purpose:
# 60-latin.conf, 49-sansserif.conf and 50-user.conf are what the rule must beat
# or follow, so a fontconfig update can change the verdict.
# DM Sans and JetBrains Mono come from another package's directory,
# hyprnux-ui/assets/fonts, where hyprnux-fonts takes the DM Sans it ships.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fonts="$here/../hyprnux-ui/assets/fonts"
rules="$here/fontconfig"
latin=/usr/share/fontconfig/conf.avail/60-latin.conf
sansserif=/usr/share/fontconfig/conf.avail/49-sansserif.conf
user=/usr/share/fontconfig/conf.avail/50-user.conf
with_rule=1
[[ ${1:-} == --without ]] && with_rule=0

for f in "$latin" "$sansserif" "$user"; do
    [[ -r $f ]] || { echo "FAIL: $f is missing (fontconfig)"; exit 1; }
done
for f in DMSans-{Regular,Medium,SemiBold,Bold}.ttf JetBrainsMono-Regular.ttf; do
    [[ -r $fonts/$f ]] || { echo "FAIL: $f is missing (hyprnux-ui's assets)"; exit 1; }
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp" XDG_CONFIG_HOME="$tmp" XDG_CACHE_HOME="$tmp"

mkdir "$tmp/hyprnux" "$tmp/other" "$tmp/conf.d"
cp "$fonts"/DMSans-{Regular,Medium,SemiBold,Bold}.ttf "$tmp/hyprnux/"
cp "$fonts/JetBrainsMono-Regular.ttf" "$tmp/other/"
# Stand-ins for Noto: JetBrains Mono's file scanned as Noto Sans (it has
# Greek, which DM Sans lacks), DM Sans's as Noto Sans Mono (it has the rupee
# sign U+20B9, which JetBrains Mono lacks) and as Noto Serif.
cp "$fonts/JetBrainsMono-Regular.ttf" "$tmp/other/Noto-Sans.ttf"
cp "$fonts/DMSans-Regular.ttf" "$tmp/other/Noto-Sans-Mono.ttf"
cp "$fonts/DMSans-Regular.ttf" "$tmp/other/Noto-Serif.ttf"

# conf.d as installed, loaded in file name order like the real one.
sed "s#/usr/share/fonts/hyprnux/#$tmp/hyprnux/#" "$rules/60-hyprnux-dm-sans.conf" >"$tmp/conf.d/60-hyprnux-dm-sans.conf"
cp "$latin" "$tmp/conf.d/60-latin.conf"
# What makes a plain "sans" or any unknown family end in sans-serif.
cp "$sansserif" "$tmp/conf.d/49-sansserif.conf"
if ((with_rule)); then
    # A missing rule is a failed check, not a config error.
    [[ -r $rules/55-hyprnux-generic-families.conf ]] && cp "$rules/55-hyprnux-generic-families.conf" "$tmp/conf.d/"
fi
rename() { # file family: scan a file under another family name
    echo "<match target=\"scan\"><test name=\"file\"><string>$tmp/other/$1</string></test>"
    echo "<edit name=\"family\" mode=\"assign\"><string>$2</string></edit></match>"
}
config() { # conf.d fonts.conf: the stand-in families and a conf.d to load
    echo '<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig>'
    echo "<dir>$tmp/hyprnux</dir><dir>$tmp/other</dir><cachedir>$tmp/cache</cachedir>"
    rename Noto-Sans.ttf "Noto Sans"
    rename Noto-Sans-Mono.ttf "Noto Sans Mono"
    rename Noto-Serif.ttf "Noto Serif"
    echo "<include>$1</include>"
    echo '</fontconfig>'
}
config "$tmp/conf.d" >"$tmp/fonts.conf"
# The same plus the real 50-user.conf, which loads what a person puts in
# ~/.config/fontconfig before everything numbered after it. Only this conf.d
# gets 50-user.conf, so the first config never sees the person's fonts.conf.
cp -r "$tmp/conf.d" "$tmp/conf-user.d"
cp "$user" "$tmp/conf-user.d/50-user.conf"
mkdir "$XDG_CONFIG_HOME/fontconfig"
cat >"$XDG_CONFIG_HOME/fontconfig/fonts.conf" <<'XML'
<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <alias binding="same"><family>sans-serif</family><prefer><family>Noto Sans</family></prefer></alias>
  <alias binding="same"><family>monospace</family><prefer><family>Noto Sans Mono</family></prefer></alias>
</fontconfig>
XML
config "$tmp/conf-user.d" >"$tmp/fonts-user.conf"
export FONTCONFIG_FILE="$tmp/fonts.conf"

rc=0
check() {
    if [[ $2 == "$3" ]]; then echo "ok: $1"; else echo "FAIL: $1 (got '$2', want '$3')"; rc=1; fi
}
# fc-match reads "sans-serif" as the family "sans" at size "serif": escape the
# dash to ask for the generic family itself, as a toolkit does.
sans='sans\-serif'
family() { fc-match -f '%{family[0]}' "$1"; }

if ((with_rule)); then
    check "sans-serif is DM Sans" "$(family "$sans")" "DM Sans"
    check "monospace is JetBrains Mono" "$(family monospace)" "JetBrains Mono"
    check "fc-match sans-serif, as typed, is DM Sans" "$(family sans-serif)" "DM Sans"
    check "Bold sans-serif is our DM Sans Bold" "$(fc-match -f '%{file}' "$sans:bold")" "$tmp/hyprnux/DMSans-Bold.ttf"
    # A glyph our font lacks goes to the next family of 60-latin.conf's list.
    check "Greek in sans-serif falls back to Noto Sans" "$(family "$sans:charset=3b1")" "Noto Sans"
    check "a rupee sign in monospace falls back to Noto Sans Mono" "$(family 'monospace:charset=20b9')" "Noto Sans Mono"
    check "a user's own sans-serif wins" "$(FONTCONFIG_FILE="$tmp/fonts-user.conf" family "$sans")" "Noto Sans"
    check "a user's own monospace wins" "$(FONTCONFIG_FILE="$tmp/fonts-user.conf" family monospace)" "Noto Sans Mono"
else
    check "without the rule, sans-serif stays Noto Sans" "$(family "$sans")" "Noto Sans"
    check "without the rule, monospace stays Noto Sans Mono" "$(family monospace)" "Noto Sans Mono"
    check "without the rule, fc-match sans-serif, as typed, is Noto Sans" "$(family sans-serif)" "Noto Sans"
fi
check "serif is not touched" "$(family serif)" "Noto Serif"
check "Noto Sans is still installed" "$(fc-list -f '%{file}\n' 'Noto Sans' | head -n1)" "$tmp/other/Noto-Sans.ttf"
check "Noto Sans Mono is still installed" "$(fc-list -f '%{file}\n' 'Noto Sans Mono' | head -n1)" "$tmp/other/Noto-Sans-Mono.ttf"
exit $rc
