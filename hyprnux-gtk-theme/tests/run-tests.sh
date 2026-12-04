#!/bin/bash
# hyprnux-gtk-theme tests: one throwaway archlinux container (unique --name, removed on
# exit) gets a copy of the package dir (nothing is written to the checkout)
# and its recipe, builds it with makepkg as a non-root user (check() runs),
# installs the result with pacman -U and runs every tests/test_*.sh there.
# Never touches the host. The recipe (PKGBUILD) is in the hyprnux-packages
# repository: HYPRNUX_PACKAGES_DIR names a checkout of it, which gives
# hyprnux-gtk-theme/PKGBUILD; a PKGBUILD in the package dir comes first.
# Without either, the test is skipped (exit 0). The few files of sibling
# crates that check() reads (SIBLING_FILES below) are copied beside the
# package dir, at /opt/<crate>/..., as the packaging tooling lays them; one
# missing on the host is an error (exit 2).
set -uo pipefail

PKG_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONTAINER="hyprnux-gtk-theme-test-$$-$(date +%s)"
IMAGE="archlinux:base-devel"

# The recipe: a PKGBUILD in the package dir (the packaging tooling lays it
# there), else the one of the hyprnux-packages checkout HYPRNUX_PACKAGES_DIR
# names. This repository alone holds none: the test is skipped.
RECIPE=""
if [[ ! -f $PKG_DIR/PKGBUILD ]]; then
    if [[ -z ${HYPRNUX_PACKAGES_DIR:-} ]]; then
        echo "skipped: hyprnux-gtk-theme/PKGBUILD is only in the hyprnux-packages repository" >&2
        echo "set HYPRNUX_PACKAGES_DIR to a checkout of hyprnux-packages to run this test" >&2
        exit 0
    fi
    RECIPE="$HYPRNUX_PACKAGES_DIR/hyprnux-gtk-theme/PKGBUILD"
    if [[ ! -f $RECIPE ]]; then
        echo "error: HYPRNUX_PACKAGES_DIR=$HYPRNUX_PACKAGES_DIR has no hyprnux-gtk-theme/PKGBUILD: it must name a checkout of hyprnux-packages" >&2
        exit 2
    fi
fi

# The files of sibling crates that makepkg reads, from the package dir: the
# same place in this repository and in the packaging view. Only check() reads
# them (meson test), and only reads: each is copied to /opt/<crate>/<path>.
SIBLING_FILES=(
    # tools/gen-radius-layer.py --check (meson test radius-layer-current)
    ../hyprnux-desktop-sync/src/gtk3-radius-layer.css
    # tools/check-chrome-sizes.py (meson test check-chrome-sizes; skipped without it)
    ../hyprnux-ui/src/tokens/sizing.rs
)
for f in "${SIBLING_FILES[@]}"; do
    if [[ ! -f $PKG_DIR/$f ]]; then
        echo "error: $PKG_DIR/$f is missing: check() reads it, the test cannot run without it" >&2
        exit 2
    fi
done

echo "== container: $CONTAINER (image $IMAGE) =="
cleanup() { docker rm -f "$CONTAINER" >/dev/null 2>&1 || true; }
trap cleanup EXIT

docker run -d --name "$CONTAINER" "$IMAGE" sleep infinity >/dev/null
docker cp "$PKG_DIR/." "$CONTAINER:/opt/hyprnux-gtk-theme"
# The recipe from hyprnux-packages, beside the sources it builds from.
[[ -z $RECIPE ]] || docker cp "$RECIPE" "$CONTAINER:/opt/hyprnux-gtk-theme/PKGBUILD"
# The sibling files beside it, root-owned and readable by all (builder reads them).
for f in "${SIBLING_FILES[@]}"; do
    dest="/opt/${f#../}"
    docker exec "$CONTAINER" mkdir -p "${dest%/*}"
    docker cp "$PKG_DIR/$f" "$CONTAINER:$dest"
    docker exec "$CONTAINER" chmod a+r "$dest"
done
# The tests refuse to run without this token (tests/common.sh): it only ever
# exists inside this container.
docker exec "$CONTAINER" sh -c 'printf "%s" "$1" > /run/hyprnux-gtk-theme-test.token' _ "$CONTAINER"

echo "== build (makepkg as non-root, check() included) =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    # gimp: the installed package is checked against its /etc/gimp/3.0 (test_package.sh).
    pacman -Syu --noconfirm --needed meson dart-sass python gimp >/dev/null
    useradd -m builder
    chown -R builder:builder /opt/hyprnux-gtk-theme
'
docker exec -u builder -w /opt/hyprnux-gtk-theme "$CONTAINER" bash -c '
    set -euo pipefail
    mkdir -p ~/build ~/pkgdest
    BUILDDIR=~/build PKGDEST=~/pkgdest makepkg --nodeps --skipinteg -f
    ls ~/pkgdest
' || { echo "== build FAILED =="; exit 1; }

echo "== install the built package (dependencies resolved) =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    pacman -U --noconfirm /home/builder/pkgdest/hyprnux-gtk-theme-[0-9]*.pkg.tar.zst
' || { echo "== install FAILED =="; exit 1; }

FAIL=0
for t in "$PKG_DIR"/tests/test_*.sh; do
    name="$(basename "$t")"
    echo
    echo "== $name =="
    docker exec -e HYPRNUX_GTK_THEME_TEST_TOKEN="$CONTAINER" "$CONTAINER" \
        bash "/opt/hyprnux-gtk-theme/tests/$name" || FAIL=1
done

echo
if (( FAIL == 0 )); then echo "== all tests passed =="; else echo "== some tests FAILED =="; fi
exit $FAIL
