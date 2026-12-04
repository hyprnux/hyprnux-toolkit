#!/bin/bash
# hyprnux-qt-style tests: one throwaway archlinux container (unique --name, removed on
# exit) gets a copy of the package dir (nothing is written to the checkout)
# and its recipe, builds it with makepkg as a non-root user (check() runs),
# installs the result with pacman -U and runs every tests/test_*.sh there.
# Never touches the host. The recipe (PKGBUILD) is in the hyprnux-packages
# repository: HYPRNUX_PACKAGES_DIR names a checkout of it, which gives
# hyprnux-qt-style/PKGBUILD; a PKGBUILD in the package dir comes first.
# Without either, the test is skipped (exit 0).
set -uo pipefail

PKG_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONTAINER="hyprnux-qt-style-test-$$-$(date +%s)"
IMAGE="archlinux:base-devel"

# The recipe: a PKGBUILD in the package dir (the packaging tooling lays it
# there), else the one of the hyprnux-packages checkout HYPRNUX_PACKAGES_DIR
# names. This repository alone holds none: the test is skipped.
RECIPE=""
if [[ ! -f $PKG_DIR/PKGBUILD ]]; then
    if [[ -z ${HYPRNUX_PACKAGES_DIR:-} ]]; then
        echo "skipped: hyprnux-qt-style/PKGBUILD is only in the hyprnux-packages repository" >&2
        echo "set HYPRNUX_PACKAGES_DIR to a checkout of hyprnux-packages to run this test" >&2
        exit 0
    fi
    RECIPE="$HYPRNUX_PACKAGES_DIR/hyprnux-qt-style/PKGBUILD"
    if [[ ! -f $RECIPE ]]; then
        echo "error: HYPRNUX_PACKAGES_DIR=$HYPRNUX_PACKAGES_DIR has no hyprnux-qt-style/PKGBUILD: it must name a checkout of hyprnux-packages" >&2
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
docker cp "$PKG_DIR/." "$CONTAINER:/opt/hyprnux-qt-style"
# The recipe from hyprnux-packages, beside the sources it builds from.
[[ -z $RECIPE ]] || docker cp "$RECIPE" "$CONTAINER:/opt/hyprnux-qt-style/PKGBUILD"
# The PKGBUILD reads the license two folders above the package dir: / here.
docker cp "$LICENSE" "$CONTAINER:/LICENSE-MIT"
# The tests refuse to run without this token (tests/common.sh): it only ever
# exists inside this container.
docker exec "$CONTAINER" sh -c 'printf "%s" "$1" > /run/hyprnux-qt-style-test.token' _ "$CONTAINER"

echo "== build (makepkg as non-root, check() included) =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    pacman -Syu --noconfirm --needed cmake qt6-base qt6-declarative qt5-base python-pyqt6 python-pyqt5 gcc pkgconf >/dev/null
    useradd -m builder
    chown -R builder:builder /opt/hyprnux-qt-style
'
docker exec -u builder -w /opt/hyprnux-qt-style "$CONTAINER" bash -c '
    set -euo pipefail
    mkdir -p ~/build ~/pkgdest
    BUILDDIR=~/build PKGDEST=~/pkgdest makepkg --nodeps --skipinteg -f
    ls ~/pkgdest
' || { echo "== build FAILED =="; exit 1; }

echo "== install the built packages (dependencies resolved) =="
docker exec "$CONTAINER" bash -c '
    set -euo pipefail
    pacman -U --noconfirm /home/builder/pkgdest/hyprnux-qt-style-[0-9]*.pkg.tar.zst \
        /home/builder/pkgdest/hyprnux-qt5-style-[0-9]*.pkg.tar.zst
' || { echo "== install FAILED =="; exit 1; }

FAIL=0
for t in "$PKG_DIR"/tests/test_*.sh; do
    name="$(basename "$t")"
    echo
    echo "== $name =="
    docker exec -e HYPRNUX_QT_STYLE_TEST_TOKEN="$CONTAINER" "$CONTAINER" \
        bash "/opt/hyprnux-qt-style/tests/$name" || FAIL=1
done

echo
if (( FAIL == 0 )); then echo "== all tests passed =="; else echo "== some tests FAILED =="; fi
exit $FAIL
