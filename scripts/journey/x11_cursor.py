"""Minimal X11 client for the journey: a white window whose left part sets a hand cursor.

Usage: x11_cursor.py CLASS FIFO [bare]. With `bare` it maps a green window that defines
no cursor at all. Otherwise the window is white (default cursor, inherited from
the root); a red 150x200 child in its top-left corner carries the core glyph cursor
`hand2` (XDefineCursor). Closes after FIFO delivers a byte. Raw protocol, as in
x11_activate.py, because the journey needs no toolkit.
"""

import struct
import sys

from x11_activate import Connection

LEFT_PTR = 68
HAND2 = 60
RED = 0xFF0000
GREEN = 0x00FF00


def bare(label, fifo):
    """A green window that never defines a cursor: it shows the root window's."""
    x = Connection()
    window = x.new_id()
    x.request(1, 0, struct.pack("<IIhhHHHHIII", window, x.root, 0, 0, 300, 200, 0, 1, 0, 2, GREEN))
    x.property(window, 67, 31, 8, f"{label}\0{label}\0".encode())
    x.request(8, 0, struct.pack("<I", window))

    with open(fifo, "rb") as trigger:
        trigger.read(1)


def main(label, fifo):
    x = Connection()
    window = x.new_id()
    x.request(
        1, 0, struct.pack("<IIhhHHHHIII", window, x.root, 0, 0, 300, 200, 0, 1, 0, 2, x.white)
    )
    x.property(window, 67, 31, 8, f"{label}\0{label}\0".encode())

    font, cursor, arrow, child = x.new_id(), x.new_id(), x.new_id(), x.new_id()
    x.request(45, 0, struct.pack("<IHH", font, 6, 0) + b"cursor")

    # Source glyph and its mask are consecutive characters of the cursor font.
    for cid, glyph in ((cursor, HAND2), (arrow, LEFT_PTR)):
        x.request(
            94,
            0,
            struct.pack(
                "<IIIHH6H", cid, font, font, glyph, glyph + 1, 0, 0, 0, 65535, 65535, 65535
            ),
        )

    # The white parent shows the arrow explicitly; the root cursor is not under test.
    x.request(2, 0, struct.pack("<III", window, 0x4000, arrow))
    # CWBackPixel (0x2) then CWCursor (0x4000), values in mask-bit order.
    x.request(
        1,
        0,
        struct.pack("<IIhhHHHHIIII", child, window, 0, 0, 150, 200, 0, 1, 0, 0x4002, RED, cursor),
    )
    x.request(8, 0, struct.pack("<I", window))
    x.request(8, 0, struct.pack("<I", child))

    with open(fifo, "rb") as trigger:
        trigger.read(1)


if __name__ == "__main__":
    (bare if sys.argv[3:] == ["bare"] else main)(*sys.argv[1:3])
