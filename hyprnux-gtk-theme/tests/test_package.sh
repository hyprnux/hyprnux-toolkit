#!/bin/bash
# Installed layout of the built package (run inside the test container).
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

for t in Hyprnux Hyprnux-dark; do
    d=/usr/share/themes/$t
    has_file $d/index.theme
    has_file $d/gtk-3.0/gtk.css
    has_file $d/gtk-4.0/gtk.css
    has_file $d/gtk-4.0/hyprnux-layer.css
    grep -q "^Name=$t\$" $d/index.theme && pass "$t index.theme names itself" || fail "$t index.theme Name"
done
# GIMP's system folder (GIMP3_SYSCONFDIR), against the GIMP run-tests.sh installs: refused
# without it.
gimp_dir=/usr/share/hyprnux/gimp/3.0
python3 /opt/hyprnux-gtk-theme/tools/check-gimp-sysconf.py --require-gimp $gimp_dir \
    && pass "GIMP system folder" || fail "GIMP system folder"
dropin=/usr/share/hyprnux/hyprland.d/40-hyprnux-gtk-theme.lua
has_file $dropin
grep -q "GIMP3_SYSCONFDIR\", \"$gimp_dir\"" $dropin \
    && pass "drop-in sets GIMP3_SYSCONFDIR" || fail "drop-in sets GIMP3_SYSCONFDIR"
lic=/usr/share/licenses/hyprnux-gtk-theme
has_file $lic/LICENSE.adw-gtk3
has_file $lic/NOTICE
grep -q 'GNU LESSER GENERAL PUBLIC LICENSE' $lic/LICENSE.adw-gtk3 && pass "LGPL text" || fail "LGPL text"
[[ -z "$(pacman -Qi hyprnux-gtk-theme | grep -E '^(Provides|Conflicts With)' | grep -v None)" ]] \
    && pass "no provides/conflicts" || fail "unexpected provides/conflicts"
finish
