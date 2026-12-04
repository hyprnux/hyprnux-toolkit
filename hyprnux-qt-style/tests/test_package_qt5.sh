#!/bin/bash
# Installed Qt 5 plugin (hyprnux-qt5-style), loaded by a real Qt 5 application
# (run inside the test container).
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

has_file /usr/lib/qt/plugins/styles/hyprnux.so
out=$(QT_QPA_PLATFORM=offscreen python -c '
from PyQt5.QtWidgets import QApplication, QStyleFactory
app = QApplication([])
keys = QStyleFactory.keys()
print("keys", keys)
assert "hyprnux" in [k.lower() for k in keys], "hyprnux not listed"
style = QStyleFactory.create("hyprnux")
assert style is not None, "create failed"
print("created", style.objectName())
' 2>&1) && pass "Qt 5 QStyleFactory lists and creates hyprnux" || fail "Qt 5 QStyleFactory: $out"
echo "$out"
deps=$(pacman -Qi hyprnux-qt5-style | sed -n 's/^Depends On *: //p')
[[ "$deps" == *qt5-base* && "$deps" != *qt6* && "$deps" != *qt5-declarative* && "$deps" != *breeze* \
    && "$deps" != *plasma-integration* ]] \
    && pass "depends: $deps" || fail "depends: $deps"
finish
