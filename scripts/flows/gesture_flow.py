"""Pointer gestures for clients and workspace swipes."""

import os
import struct

from color_tuning_flow import reconfigure
from flow_session import line
from input_devices import EV_SYN, devices, lines_until, pointer_to_window
from layout_flow import BG

MOUSE = ("mouse", "Test Mouse")
PAD = ("touchpad", "Test Touchpad")
MS = 1_000
CLIENT_COLOR = 127
SYN_CONFIG = 1


def gestures(client, last):
    """Gesture lines up to the first one matching `last`."""
    return lines_until(client.stderr, last)


def touchpad_pinch():
    with devices("", MOUSE, PAD) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        # Two fingers spreading from 20 mm to 40 mm apart double the scale.
        pad.down(1_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.move(1_010 * MS, (0, 300, 300), (1, 700, 300))
        pad.up(1_020 * MS, 0, 1)
        assert gestures(client, r"^pinch end false$") == [
            "pinch begin 2",
            "pinch update 2.00 0",
            "pinch end false",
        ]

        # Turning the fingers about their centre reports the rotation and new scale.
        pad.down(2_000 * MS, (0, 400, 300), (1, 600, 300))
        pad.move(2_010 * MS, (0, 400, 340), (1, 600, 260))
        pad.move(2_020 * MS, (0, 400, 380), (1, 600, 220))
        pad.up(2_030 * MS, 0, 1)
        assert gestures(client, r"^pinch end false$") == [
            "pinch begin 2",
            "pinch update 1.28 -39",
            "pinch end false",
        ]


def touchpad_hold_swipe():
    with devices(
        "gestures {\n swipe-4-left = client\n swipe-4-right = client\n}\n", MOUSE, PAD
    ) as (s, client, fakes):
        pad = fakes["touchpad"]
        pointer_to_window(client, fakes["mouse"])

        # Resting three fingers is a hold, long enough that it is no tap.
        pad.down(1_000 * MS, (0, 300, 300), (1, 500, 300), (2, 700, 300))
        pad.up(1_300 * MS, 0, 1, 2)
        assert gestures(client, r"^hold end false$") == ["hold begin 3", "hold end false"]

        # Moving them turns the hold into a swipe; every update follows the fingers.
        pad.down(2_000 * MS, (0, 300, 300), (1, 500, 300), (2, 700, 300), (3, 900, 300))
        pad.move(2_010 * MS, *[(slot, x, 340) for slot, x in enumerate((300, 500, 700, 900))])
        pad.move(2_020 * MS, *[(slot, x, 380) for slot, x in enumerate((300, 500, 700, 900))])
        pad.up(2_400 * MS, 0, 1, 2, 3)
        assert gestures(client, r"^swipe end false$") == [
            "hold begin 4",
            "hold end true",
            "swipe begin 4",
            "swipe update 0 60",
            "swipe end false",
        ]


def touchpad_workspace_swipe():
    def swipe(pad, start_us, step, fingers=(300, 500, 700), preview=None):
        pad.down(start_us, *[(slot, x, 300) for slot, x in enumerate(fingers)])

        for index in range(1, 4):
            moved = [(slot, x + step * index, 300) for slot, x in enumerate(fingers)]
            pad.move(start_us + index * 10 * MS, *moved)

        if preview is not None:
            preview()

        pad.up(start_us + 100 * MS, *range(len(fingers)))

    with devices("", PAD, window=False) as (s, _, fakes):
        pad = fakes["touchpad"]
        s.client(CLIENT_COLOR)
        s.pixels((160, 120, CLIENT_COLOR))

        def swipe_pixels(*samples):
            # A SYN_CONFIG on the same FIFO fences the preceding input.
            os.write(pad.fd, struct.pack("<qqHHi", 0, 0, EV_SYN, SYN_CONFIG, 0))
            line(s.wm.stderr, rb"^fake input applied$")
            s.pixels(*samples)

        # Dragging three fingers left moves on to the next workspace, empty here.
        swipe(
            pad,
            1_000 * MS,
            -40,
            preview=lambda: swipe_pixels((85, 120, CLIENT_COLOR), (260, 120, BG)),
        )
        swipe_pixels((160, 120, BG))

        # Dragging right returns, four fingers as well.
        swipe(pad, 2_000 * MS, 40, fingers=(200, 400, 600, 800))
        swipe_pixels((160, 120, CLIENT_COLOR))

        # A short swipe changes nothing.
        pad.down(3_000 * MS, (0, 300, 300), (1, 500, 300), (2, 700, 300))
        pad.move(3_010 * MS, (0, 270, 300), (1, 470, 300), (2, 670, 300))
        pad.move(3_020 * MS, (0, 240, 300), (1, 440, 300), (2, 640, 300))
        pad.up(3_100 * MS, 0, 1, 2)
        swipe_pixels((160, 120, CLIENT_COLOR))

        # A fast short swipe commits on release.
        pad.down(3_200 * MS, (0, 300, 300), (1, 500, 300), (2, 700, 300))
        pad.move(3_210 * MS, (0, 260, 300), (1, 460, 300), (2, 660, 300))
        pad.move(3_220 * MS, (0, 240, 300), (1, 440, 300), (2, 640, 300))
        pad.up(3_230 * MS, 0, 1, 2)
        swipe_pixels((160, 120, BG))
        swipe(pad, 3_400 * MS, 40)
        swipe_pixels((160, 120, CLIENT_COLOR))

        # Switched off, the swipe stays where it is.
        reconfigure(s, "workspace-swipe = no\n")
        swipe(pad, 4_000 * MS, -40)
        swipe_pixels((160, 120, CLIENT_COLOR))
        s.finish()


GESTURE_FLOWS = (touchpad_pinch, touchpad_hold_swipe, touchpad_workspace_swipe)
