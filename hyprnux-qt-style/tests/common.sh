#!/bin/bash
# hyprnux-qt-style tests: shared helpers, sourced by every test_*.sh. They install a
# package as root: they must never run on a real machine. run-tests.sh writes
# a per-run token inside its container only and passes the same value to every
# test; anything else refuses to start.
set -uo pipefail

if [[ ! -f /.dockerenv || -z "${HYPRNUX_QT_STYLE_TEST_TOKEN:-}" \
      || "$(cat /run/hyprnux-qt-style-test.token 2>/dev/null)" != "$HYPRNUX_QT_STYLE_TEST_TOKEN" ]]; then
    echo "refusing to run: hyprnux-qt-style tests only run inside the container run-tests.sh creates" >&2
    exit 2
fi

TESTS_FAILED=0
pass() { echo "  ok   - $*"; }
fail() { TESTS_FAILED=$((TESTS_FAILED + 1)); echo "  FAIL - $*"; }
has_file() { [[ -s "$1" ]] && pass "$1" || fail "missing or empty: $1"; }
finish() { (( TESTS_FAILED == 0 )); }
