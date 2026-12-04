#!/bin/bash
# fontconfig/60-hyprnux-dm-sans.conf against a private fontconfig: our
# eighteen faces in a stand-in for /usr/share/fonts/hyprnux, another DM Sans
# (a Regular, a Bold and an Italic) and another family beside them, the rule
# (or not, with --without) and the system's own 90-synthetic.conf, which
# slants or emboldens a face that is missing: every weight and italic must
# come back as its own file with neither. --root DIR checks a built package
# instead (DIR/usr/share/fonts/hyprnux and the rule in its conf.avail).
# Never reads the host's fonts or config, except 90-synthetic.conf, on
# purpose: it is what would fake a face we lack.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# hyprnux-ui's vendored faces, where the package takes the DM Sans it ships.
fonts="$here/../hyprnux-ui/assets/fonts"
rule="$here/fontconfig/60-hyprnux-dm-sans.conf"
# Only the stand-in for another family; JetBrains Mono is not ours to ship.
mono="$fonts/JetBrainsMono-Regular.ttf"
synthetic=/usr/share/fontconfig/conf.avail/90-synthetic.conf
with_rule=1
while (($#)); do
    case $1 in
        --without) with_rule=0 ;;
        --root) fonts="$2/usr/share/fonts/hyprnux" rule="$2/usr/share/fontconfig/conf.avail/60-hyprnux-dm-sans.conf"; shift ;;
        *) echo "usage: $0 [--without] [--root DIR]" >&2; exit 2 ;;
    esac
    shift
done
[[ -r $synthetic ]] || { echo "FAIL: $synthetic is missing (fontconfig)"; exit 1; }

# Weight constant and file stem of each face, as the PKGBUILD installs them.
weights=(thin extralight light regular medium semibold bold extrabold black)
romans=(Thin ExtraLight Light Regular Medium SemiBold Bold ExtraBold Black)
italics=(ThinItalic ExtraLightItalic LightItalic Italic MediumItalic SemiBoldItalic BoldItalic ExtraBoldItalic BlackItalic)

for face in "${romans[@]}" "${italics[@]}"; do
    [[ -r $fonts/DMSans-$face.ttf ]] || { echo "FAIL: DMSans-$face.ttf is missing ($fonts)"; exit 1; }
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp" XDG_CONFIG_HOME="$tmp" XDG_CACHE_HOME="$tmp"

mkdir "$tmp/hyprnux" "$tmp/other"
for face in "${romans[@]}" "${italics[@]}"; do cp "$fonts/DMSans-$face.ttf" "$tmp/hyprnux/"; done
# Another DM Sans: copies of ours under other names, as a second install
# (such as ~/.local/share/fonts) would put them.
cp "$fonts/DMSans-Regular.ttf" "$tmp/other/Other-Regular.ttf"
cp "$fonts/DMSans-Bold.ttf" "$tmp/other/Other-Bold.ttf"
cp "$fonts/DMSans-Italic.ttf" "$tmp/other/Other-Italic.ttf"
cp "$mono" "$tmp/other/"
sed "s#/usr/share/fonts/hyprnux/#$tmp/hyprnux/#" "$rule" >"$tmp/rule.conf"
{
    echo '<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig>'
    echo "<dir>$tmp/hyprnux</dir><dir>$tmp/other</dir><cachedir>$tmp/cache</cachedir>"
    if ((with_rule)); then echo "<include>$tmp/rule.conf</include>"; fi
    echo "<include>$synthetic</include>"
    echo '</fontconfig>'
} >"$tmp/fonts.conf"
export FONTCONFIG_FILE="$tmp/fonts.conf"

rc=0
check() {
    if [[ $2 == "$3" ]]; then echo "ok: $1"; else echo "FAIL: $1 (got '$2', want '$3')"; rc=1; fi
}
# The file a request resolves to, then what fontconfig fakes on top of it:
# embolden for a missing bold, a slanting matrix for a missing italic.
face() { fc-match -f '%{file} embolden=%{embolden} matrix=%{matrix}' "$1"; }

want=""
for face in "${romans[@]}" "${italics[@]}"; do want+="$tmp/hyprnux/DMSans-$face.ttf "; done
check "DM Sans is our eighteen faces" "$(fc-list -f '%{file}\n' 'DM Sans' | sort | tr '\n' ' ')" \
    "$(tr ' ' '\n' <<<"$want" | sed '/^$/d' | sort | tr '\n' ' ')"
for i in "${!weights[@]}"; do
    check "${weights[i]} is our ${romans[i]}, drawn as is" "$(face "DM Sans:${weights[i]}")" \
        "$tmp/hyprnux/DMSans-${romans[i]}.ttf embolden= matrix="
    check "${weights[i]} italic is our ${italics[i]}, drawn as is" "$(face "DM Sans:${weights[i]}:italic")" \
        "$tmp/hyprnux/DMSans-${italics[i]}.ttf embolden= matrix="
done
# The same check sees a faked face: JetBrains Mono here has no Bold Italic.
check "a missing face would show as faked" "$(fc-match -f '%{embolden} %{slant}' 'JetBrains Mono:bold:italic')" "True 110"
check "another family is kept" "$(fc-list -f '%{file}' 'JetBrains Mono')" "$tmp/other/JetBrainsMono-Regular.ttf"
exit $rc
