"""X11 client for the journey: logs the pointer button events the X server delivers to it.

Usage: x11_buttons.py CLASS LOG. Maps a window (core ButtonPress/ButtonRelease selected) and
selects XInput2 raw button events on the root, as a native X11 input hook does. Appends
`ready`, then `raw press N`, `raw release N`, `core press N` or `core release N` to LOG, one
line per event. Raw protocol, as in x11_activate.py.
"""

import struct
import sys

from x11_activate import Connection

PRESS, RELEASE = 4, 5
RAW_PRESS, RAW_RELEASE = 15, 16
GENERIC = 35


def extension(x, name):
    x.request(98, 0, struct.pack("<HH", len(name), 0) + name.encode())
    reply = x.read(32)
    assert reply[8], f"{name} missing"

    return reply[9]


def main(label, log, mode=""):
    hook = mode == "bare"
    x = Connection()
    window = x.new_id()
    # CWBackPixel white, CWEventMask ButtonPress|ButtonRelease.
    x.request(
        1,
        0,
        struct.pack("<IIhhHHHHIIII", window, x.root, 0, 0, 300, 200, 0, 1, 0, 0x802, x.white, 12),
    )
    x.property(window, 67, 31, 8, f"{label}\0{label}\0".encode())
    xi = extension(x, "XInputExtension")
    x.request(xi, 47, struct.pack("<HH", 2, 0))
    x.read(32)
    # Master devices (1): XI_RawButtonPress (15) and XI_RawButtonRelease (16).
    # A `bare` hook also records raw keys (13, 14) and never maps a window.
    mask = bytes((0, 0xE0 if hook else 0x80, 0x01, 0))
    x.request(xi, 46, struct.pack("<IHH", x.root, 1, 0) + struct.pack("<HH", 1, 1) + mask)

    if not hook:
        x.request(8, 0, struct.pack("<I", window))

    x.request(43, 0, b"")
    x.read(32)

    with open(log, "a", buffering=1) as out:
        out.write("ready\n")

        while True:
            event = x.read(32)
            kind = event[0] & 0x7F

            if kind == GENERIC:
                extra = struct.unpack_from("<I", event, 4)[0] * 4
                event += x.read(extra)
                evtype = struct.unpack_from("<H", event, 8)[0]
                detail = struct.unpack_from("<I", event, 16)[0]
                name = {RAW_PRESS: "press", RAW_RELEASE: "release"}.get(evtype)
                key = {13: "press", 14: "release"}.get(evtype)

                if name:
                    out.write(f"raw {name} {detail}\n")
                elif key:
                    out.write(f"rawkey {key} {detail}\n")
            elif kind in (PRESS, RELEASE):
                out.write(f"core {'press' if kind == PRESS else 'release'} {event[1]}\n")


if __name__ == "__main__":
    main(*sys.argv[1:4])
