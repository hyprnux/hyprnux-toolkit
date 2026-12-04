#!/bin/bash
# Installed plugin, loaded by a real Qt application (run inside the test container).
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

has_file /usr/lib/qt6/plugins/styles/hyprnux.so
out=$(QT_QPA_PLATFORM=offscreen python -c '
from PyQt6.QtWidgets import QApplication, QStyleFactory
app = QApplication([])
keys = QStyleFactory.keys()
print("keys", keys)
assert "hyprnux" in [k.lower() for k in keys], "hyprnux not listed"
style = QStyleFactory.create("hyprnux")
assert style is not None, "create failed"
print("created", style.name())
' 2>&1) && pass "QStyleFactory lists and creates hyprnux" || fail "QStyleFactory: $out"
echo "$out"
deps=$(pacman -Qi hyprnux-qt-style | sed -n 's/^Depends On *: //p')
[[ "$deps" == *qt6-base* && "$deps" == *qt6-declarative* && "$deps" != *breeze* && "$deps" != *plasma-integration* ]] \
    && pass "depends: $deps" || fail "depends: $deps"
finish
