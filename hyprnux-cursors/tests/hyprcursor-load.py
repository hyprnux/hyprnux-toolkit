#!/usr/bin/env python3
"""Loads the installed themes with libhyprcursor itself (what Hyprland uses), by name:
each one is found in its own folder and loads its shapes. Hyprnux links to the dark
theme's shapes under its own manifest name, so Hyprnux-Black must still find its own
folder, not Hyprnux.

    tests/hyprcursor-load.py <icons-dir>
"""

import ctypes
import sys

LOGFUNC = ctypes.CFUNCTYPE(None, ctypes.c_int, ctypes.c_char_p)

lib = ctypes.CDLL("libhyprcursor.so.0")
lib.hyprcursor_manager_create_with_logger.restype = ctypes.c_void_p
lib.hyprcursor_manager_create_with_logger.argtypes = [ctypes.c_char_p, LOGFUNC]
lib.hyprcursor_manager_valid.argtypes = [ctypes.c_void_p]
lib.hyprcursor_manager_free.argtypes = [ctypes.c_void_p]

failed = False
for theme in ("Hyprnux-Black", "Hyprnux-White", "Hyprnux"):
    log = []
    keep = LOGFUNC(lambda level, msg: log.append(msg.decode(errors="replace")))
    manager = lib.hyprcursor_manager_create_with_logger(theme.encode(), keep)
    found = f"Found theme {theme} at {sys.argv[1]}/{theme}"
    errors = []
    if not manager or not lib.hyprcursor_manager_valid(manager):
        errors.append("not valid")
    if not any(line.strip() == found for line in log):
        errors.append(f"not found at {sys.argv[1]}/{theme}")
    if manager:
        lib.hyprcursor_manager_free(manager)
    for e in errors:
        print(f"hyprcursor {theme}: {e}")
    if errors:
        print("\n".join(f"    {line.strip()}" for line in log))
    else:
        print(f"hyprcursor {theme}: loaded from {sys.argv[1]}/{theme}")
    failed |= bool(errors)

sys.exit(1 if failed else 0)
