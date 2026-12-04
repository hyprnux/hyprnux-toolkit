#!/bin/bash
# hyprnux-gtk-theme tests: shared helpers, sourced by every test_*.sh. They install a
# package as root: they must never run on a real machine. run-tests.sh writes
# a per-run token inside its container only and passes the same value to every
# test; anything else refuses to start.
set -uo pipefail

if [[ ! -f /.dockerenv || -z "${HYPRNUX_GTK_THEME_TEST_TOKEN:-}" \
      || "$(cat /run/hyprnux-gtk-theme-test.token 2>/dev/null)" != "$HYPRNUX_GTK_THEME_TEST_TOKEN" ]]; then
    echo "refusing to run: hyprnux-gtk-theme tests only run inside the container run-tests.sh creates" >&2
    exit 2
fi

TESTS_FAILED=0
pass() { echo "  ok   - $*"; }
fail() { TESTS_FAILED=$((TESTS_FAILED + 1)); echo "  FAIL - $*"; }
has_file() { [[ -s "$1" ]] && pass "$1" || fail "missing or empty: $1"; }
finish() { (( TESTS_FAILED == 0 )); }
