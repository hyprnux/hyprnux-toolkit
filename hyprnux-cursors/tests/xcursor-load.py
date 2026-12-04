#!/usr/bin/env python3
"""Loads installed cursors with libXcursor itself (the reader every toolkit uses),
not with check-theme.py's own reader: a fixed cursor and the animated one.

    tests/xcursor-load.py <icons-dir>
"""

import ctypes
import sys

UINT = ctypes.c_uint


class XcursorImage(ctypes.Structure):
    _fields_ = [("version", UINT), ("size", UINT), ("width", UINT), ("height", UINT),
                ("xhot", UINT), ("yhot", UINT), ("delay", UINT),
                ("pixels", ctypes.POINTER(UINT))]


class XcursorImages(ctypes.Structure):
    _fields_ = [("nimage", ctypes.c_int), ("images", ctypes.POINTER(ctypes.POINTER(XcursorImage))),
                ("name", ctypes.c_char_p)]


lib = ctypes.CDLL("libXcursor.so.1")
lib.XcursorFilenameLoadImages.restype = ctypes.POINTER(XcursorImages)
lib.XcursorFilenameLoadImages.argtypes = [ctypes.c_char_p, ctypes.c_int]
lib.XcursorImagesDestroy.argtypes = [ctypes.POINTER(XcursorImages)]

# (theme, cursor, requested size, images, xhot, yhot, delay): hotspots are
# round(size * h / 24) of cursors.json's (2, 2) and (12, 12).
CASES = [
    ("Hyprnux-Black", "left_ptr", 24, 1, 2, 2, 0),
    ("Hyprnux-White", "default", 48, 1, 4, 4, 0),
    ("Hyprnux-Black", "wait", 40, 12, 20, 20, 50),
    ("Hyprnux-White", "watch", 24, 12, 12, 12, 50),
    ("Hyprnux", "left_ptr", 32, 1, 3, 3, 0),
]

failed = False
for theme, cursor, size, count, xhot, yhot, delay in CASES:
    path = f"{sys.argv[1]}/{theme}/cursors/{cursor}".encode()
    images = lib.XcursorFilenameLoadImages(path, size)
    if not images:
        print(f"{theme}/{cursor}: libXcursor loads nothing")
        failed = True
        continue
    got = images.contents
    errors = []
    if got.nimage != count:
        errors.append(f"{got.nimage} images, expected {count}")
    for k in range(got.nimage):
        img = got.images[k].contents
        if (img.size, img.width, img.height) != (size, size, size):
            errors.append(f"image {k}: size {img.size} {img.width}x{img.height}")
        if (img.xhot, img.yhot, img.delay) != (xhot, yhot, delay):
            errors.append(f"image {k}: hotspot {img.xhot},{img.yhot} delay {img.delay}")
        pixels = [img.pixels[i] for i in range(img.width * img.height)]
        if not any(p >> 24 == 255 for p in pixels):
            errors.append(f"image {k}: no opaque pixel")
        # Premultiplied: no color channel above its alpha.
        if any(max((p >> 16) & 255, (p >> 8) & 255, p & 255) > p >> 24 for p in pixels):
            errors.append(f"image {k}: not premultiplied")
    lib.XcursorImagesDestroy(images)
    for e in dict.fromkeys(errors):
        print(f"{theme}/{cursor} at {size}: {e}")
    failed |= bool(errors)
    if not errors:
        print(f"{theme}/{cursor} at {size}: {count} image(s), hotspot {xhot},{yhot}, delay {delay}")

sys.exit(1 if failed else 0)
