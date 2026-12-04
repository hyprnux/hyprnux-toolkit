#!/usr/bin/env python3
"""Check Hyprnux's GIMP system folder against the installed GIMP.

    check-gimp-sysconf.py [--require-gimp] DIR [GIMP_SYSCONF]

DIR is the folder GIMP3_SYSCONFDIR points at (installed: /usr/share/hyprnux/gimp/3.0),
GIMP_SYSCONF GIMP's own (default /etc/gimp/3.0). DIR must hold our gimprc and, for every
other file GIMP ships there, a link to it: a file GIMP adds later would otherwise be left
out. No link may be dead (a file GIMP no longer ships). Without GIMP there is nothing to
compare: that fails with --require-gimp (the package test, which installs GIMP), and is
only reported otherwise (check(), in a chroot without GIMP).
"""

import os
import sys


def main(argv):
    require = "--require-gimp" in argv
    argv = [a for a in argv if a != "--require-gimp"]
    if len(argv) not in (2, 3):
        sys.exit(__doc__)
    ours = argv[1]
    gimp = argv[2] if len(argv) == 3 else "/etc/gimp/3.0"
    problems = []
    gimprc = os.path.join(ours, "gimprc")
    if not os.path.isfile(gimprc) or os.path.islink(gimprc):
        problems.append("gimprc: missing, or a link instead of our own file")
    if not os.path.isdir(gimp):
        if require:
            problems.append(f"GIMP is not installed ({gimp} missing): nothing to compare against")
        if problems:
            sys.exit("\n".join(problems))
        print(f"nothing compared: GIMP is not installed ({gimp} missing)")
        return 0
    for name in sorted(os.listdir(gimp)):
        if name == "gimprc":
            continue
        path = os.path.join(ours, name)
        target = os.path.join(gimp, name)
        if not os.path.islink(path):
            problems.append(f"{name}: GIMP ships it, no link to it")
        elif os.readlink(path) != target:
            problems.append(f"{name}: links to {os.readlink(path)}, not {target}")
    for name in sorted(os.listdir(ours)):
        path = os.path.join(ours, name)
        if os.path.islink(path) and not os.path.exists(path):
            problems.append(f"{name}: dead link to {os.readlink(path)}")
    if problems:
        sys.exit("\n".join(problems))
    print(f"{ours}: our gimprc and a link for every other file of {gimp}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
