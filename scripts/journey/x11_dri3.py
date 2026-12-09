"""X11 client for the `xwayland-dri3` journey.

Usage: x11_dri3.py CLASS FIFO RESULT. Maps a blue 300x200 window, asks the X server whether it
advertises DRI3 (QueryExtension) and writes `dri3=1|0` to RESULT, then closes after FIFO
delivers a byte. Raw protocol, as in x11_activate.py.
"""

import struct
import sys

from x11_activate import Connection

BLUE = 0x0000FF


def has_extension(x, name):
    x.request(98, 0, struct.pack("<HH", len(name), 0) + name.encode())

    while True:
        reply = x.read(32)

        if reply[0] == 1:
            return reply[8] == 1


def main(label, fifo, result):
    x = Connection()
    window = x.new_id()
    x.request(1, 0, struct.pack("<IIhhHHHHIII", window, x.root, 0, 0, 300, 200, 0, 1, 0, 2, BLUE))
    x.property(window, 67, 31, 8, f"{label}\0{label}\0".encode())
    x.request(8, 0, struct.pack("<I", window))

    with open(result, "w") as out:
        out.write(f"dri3={int(has_extension(x, 'DRI3'))}\n")

    with open(fifo, "rb") as trigger:
        trigger.read(1)


if __name__ == "__main__":
    main(*sys.argv[1:4])
