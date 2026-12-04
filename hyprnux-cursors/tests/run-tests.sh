#!/bin/bash
# hyprnux-cursors tests: one throwaway archlinux container (unique --name, removed
# on exit) gets a copy of the package dir (nothing is written to the checkout)
# and its recipe, builds it with makepkg as a non-root user (check() runs),
# installs the result with pacman -U and checks the installed themes. Never
# touches the host. The recipe (PKGBUILD) is in the hyprnux-packages
# repository: HYPRNUX_PACKAGES_DIR names a checkout of it, which gives
# hyprnux-cursors/PKGBUILD; a PKGBUILD in the package dir comes first.
# Without either, the test is skipped (exit 0).
set -uo pipefail

PKG_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONTAINER="hyprnux-cursors-test-$$-$(date +%s)"
IMAGE="archlinux:base-devel"

# The recipe: a PKGBUILD in the package dir (the packaging tooling lays it
# there), else the one of the hyprnux-packages checkout HYPRNUX_PACKAGES_DIR
# names. This repository alone holds none: the test is skipped.
RECIPE=""
if [[ ! -f $PKG_DIR/PKGBUILD ]]; then
    if [[ -z ${HYPRNUX_PACKAGES_DIR:-} ]]; then
        echo "skipped: hyprnux-cursors/PKGBUILD is only in the hyprnux-packages repository" >&2
        echo "set HYPRNUX_PACKAGES_DIR to a checkout of hyprnux-packages to run this test" >&2
        exit 0
    fi
    RECIPE="$HYPRNUX_PACKAGES_DIR/hyprnux-cursors/PKGBUILD"
    if [[ ! -f $RECIPE ]]; then
        echo "error: HYPRNUX_PACKAGES_DIR=$HYPRNUX_PACKAGES_DIR has no hyprnux-cursors/PKGBUILD: it must name a checkout of hyprnux-packages" >&2
        exit 2
    fi
fi

# The license text: at the root of this repository, one folder above the
# package dir; in the packaging tooling's view, which lays the package dir in
# packages/, two folders above it. The first of the two that is a file.
LICENSE=""
for f in "$PKG_DIR/../LICENSE-MIT" "$PKG_DIR/../../LICENSE-MIT"; do
    if [[ -f $f ]]; then LICENSE=$f; break; fi
done
if [[ -z $LICENSE ]]; then
    echo "error: no LICENSE-MIT one or two folders above $PKG_DIR" >&2
    exit 2
fi

echo "== container: $CONTAINER (image $IMAGE) =="
cleanup() { docker rm -f "$CONTAINER" >/dev/null 2>&1 || true; }
trap cleanup EXIT

docker run -d --name "$CONTAINER" "$IMAGE" sleep infinity >/dev/null
docker cp "$PKG_DIR/." "$CONTAINER:/opt/hyprnux-cursors"
# The recipe from hyprnux-packages, beside the sources it builds from.
[[ -z $RECIPE ]] || docker cp "$RECIPE" "$CONTAINER:/opt/hyprnux-cursors/PKGBUILD"
# The PKGBUILD reads the license two folders above the package dir: / here.
docker cp "$LICENSE" "$CONTAINER:/LICENSE-MIT"

echo "== build (makepkg as non-root, check() included) =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    pacman -Syu --noconfirm --needed python python-pillow librsvg hyprcursor libxcursor >/dev/null
    useradd -m builder
    chown -R builder:builder /opt/hyprnux-cursors
'
docker exec -u builder -w /opt/hyprnux-cursors "$CONTAINER" bash -c '
    set -euo pipefail
    mkdir -p ~/build ~/pkgdest
    BUILDDIR=~/build PKGDEST=~/pkgdest makepkg --nodeps --skipinteg -f
    ls ~/pkgdest
' || { echo "== build FAILED =="; exit 1; }

echo "== install the built package =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    pacman -U --noconfirm /home/builder/pkgdest/hyprnux-cursors-[0-9]*.pkg.tar.zst
' || { echo "== install FAILED =="; exit 1; }

echo "== installed themes =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    python /opt/hyprnux-cursors/tools/check-theme.py /usr/share/icons
    for t in Hyprnux-Black Hyprnux-White Hyprnux; do
        grep -qx "Name\[fr\]=.*" "/usr/share/icons/$t/index.theme"
        [[ $(readlink "/usr/share/icons/$t/cursors/left_ptr") == default ]]
        [[ -f "/usr/share/icons/$t/manifest.hl" ]]
    done
    # Hyprnux is the dark theme under its own name: links into it, Inherits for libXcursor.
    [[ $(readlink /usr/share/icons/Hyprnux/cursors) == ../Hyprnux-Black/cursors ]]
    grep -qx "Inherits=Hyprnux-Black" /usr/share/icons/Hyprnux/index.theme
    # Nothing but the three themes, all readable.
    [[ $(pacman -Qlq hyprnux-cursors | grep -c "^/usr/share/icons/[^/]*/$") == 3 ]]
    ! find /usr/share/icons/Hyprnux /usr/share/icons/Hyprnux-* ! -perm -444 | grep -q .
' || { echo "== installed themes FAILED =="; exit 1; }

echo "== libXcursor reads the installed cursors =="
docker exec "$CONTAINER" python /opt/hyprnux-cursors/tests/xcursor-load.py /usr/share/icons \
    || { echo "== libXcursor FAILED =="; exit 1; }

echo "== libhyprcursor finds and loads each theme by name =="
docker exec "$CONTAINER" python /opt/hyprnux-cursors/tests/hyprcursor-load.py /usr/share/icons \
    || { echo "== libhyprcursor FAILED =="; exit 1; }

echo "== the check refuses an inheriting theme that links elsewhere =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    cp -a /usr/share/icons /tmp/relinked
    ln -sfn ../Hyprnux-White/cursors /tmp/relinked/Hyprnux/cursors
    if out=$(python /opt/hyprnux-cursors/tools/check-theme.py /tmp/relinked 2>&1); then
        echo "check-theme passed Hyprnux linking to Hyprnux-White" >&2; exit 1
    fi
    grep -q "Hyprnux/cursors: not Hyprnux-Black/cursors" <<<"$out"
' || { echo "== inheriting link refusal FAILED =="; exit 1; }

echo "== the check refuses an SVG Hyprland must not render =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    cp -a /usr/share/icons/Hyprnux-Black /usr/share/icons/Hyprnux-White /tmp/
    python - <<PY
import zipfile
with zipfile.ZipFile("/tmp/Hyprnux-White/hyprcursors/wait.hlc") as z:
    files = {n: z.read(n) for n in z.namelist()}
files["wait-00.svg"] = files["wait-00.svg"].replace(b"</svg>", b"<image href=\"file:///etc/passwd\"/></svg>")
with zipfile.ZipFile("/tmp/Hyprnux-White/hyprcursors/wait.hlc", "w") as z:
    for n, data in files.items():
        z.writestr(n, data)
PY
    if out=$(python /opt/hyprnux-cursors/tools/check-theme.py /tmp 2>&1); then
        echo "check-theme passed an SVG with an outside reference" >&2; exit 1
    fi
    grep -q "wait-00.svg has a DOCTYPE, a script, embedded content or an outside reference" <<<"$out"
' || { echo "== SVG refusal FAILED =="; exit 1; }

echo "== the check refuses an arrow that is not tilted =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    cp -a /opt/hyprnux-cursors /tmp/untilted
    python - <<PY
import json
p = "/tmp/untilted/cursors.json"
cfg = json.load(open(p))
cfg["arrow"]["tilt"] = 0
json.dump(cfg, open(p, "w"))
PY
    mkdir /tmp/untilted-out
    python /tmp/untilted/tools/build-theme.py /tmp/untilted-out >/dev/null
    if out=$(python /tmp/untilted/tools/check-theme.py /tmp/untilted-out 2>&1); then
        echo "check-theme passed an arrow with no tilt" >&2; exit 1
    fi
    grep -q "Hyprnux-Black/default: arrow axis 35" <<<"$out"
' || { echo "== tilt refusal FAILED =="; exit 1; }

echo "== the build refuses an arrow drawing and its config that disagree, or an arrow value other than true =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    for case in "del c[\"shapes\"][\"help\"][\"arrow\"]" "c[\"shapes\"][\"cell\"][\"arrow\"] = True" \
            "c[\"shapes\"][\"no-drop\"][\"arrow\"] = {\"tilt\": 4}"; do
        rm -rf /tmp/mismatch /tmp/mismatch-out && cp -a /opt/hyprnux-cursors /tmp/mismatch && mkdir /tmp/mismatch-out
        python -c "import json; p = \"/tmp/mismatch/cursors.json\"; c = json.load(open(p)); $case; json.dump(c, open(p, \"w\"))"
        if python /tmp/mismatch/tools/build-theme.py /tmp/mismatch-out >/dev/null 2>&1; then
            echo "build-theme accepted: $case" >&2; exit 1
        fi
    done
' || { echo "== arrow mismatch refusal FAILED =="; exit 1; }

echo "== all tests passed =="
