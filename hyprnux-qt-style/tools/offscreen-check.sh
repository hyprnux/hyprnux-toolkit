#!/usr/bin/env bash
# Render the Qt gallery offscreen with the built style, dark and light, and run
# the config self-test. Touches nothing outside PREFIX/OUTDIR (sandboxed XDG
# dirs), so it is safe to run while a desktop session is live.
#
#   tools/offscreen-check.sh <install-prefix> <output-dir>
set -euo pipefail

prefix=${1:?usage: offscreen-check.sh <install-prefix> <output-dir>}
out=${2:?usage: offscreen-check.sh <install-prefix> <output-dir>}
here=$(cd "$(dirname "$0")/.." && pwd)

plugins=$(find "$prefix" -type d -path '*/plugins' | head -n 1)
[ -n "$plugins" ] || { echo "no plugins dir under $prefix" >&2; exit 1; }

mkdir -p "$out"
sandbox=$(mktemp -d "$out/sandbox.XXXXXX")
trap 'rm -rf "$sandbox"' EXIT

run() {
    env QT_QPA_PLATFORM=offscreen QT_STYLE_OVERRIDE=hyprnux QT_PLUGIN_PATH="$plugins" \
        XDG_STATE_HOME="$sandbox/state" XDG_CONFIG_HOME="$sandbox/config" XDG_CACHE_HOME="$sandbox/cache" \
        HOME="$sandbox/home" python3 "$here/gallery/qt-gallery.py" "$@"
}

for mode in dark light; do
    mkdir -p "$sandbox/state/hyprnux"
    printf '{"version":1,"mode":"%s"}\n' "$mode" > "$sandbox/state/hyprnux/qt-style.json"
    # Two runs: an open menu takes focus from the focused widget and hides its ring.
    run --grab "$out/gallery-$mode.png"
    run --grab "$out/gallery-$mode-open.png" --open-menu
done
rm -rf "$sandbox/state"
run --self-test
