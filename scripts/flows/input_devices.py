"""Fake evdev devices for flows: FIFOs wm reads like `/dev/input/event*` nodes.

Records are `struct input_event` with caller-chosen timestamps, so timing
rules (taps, typing) are exact and nothing sleeps. wm applies each record at
once; flows wait on the lines the `flow-client input` window prints.
"""

import os
import re
import struct
import subprocess as sp
from contextlib import contextmanager

from flow_session import HELPER, line, scratch, session

EV_SYN, EV_KEY, EV_REL, EV_ABS = 0, 1, 2, 3
REL_X, REL_Y, REL_HWHEEL, REL_WHEEL = 0, 1, 6, 8
ABS_MT_SLOT, ABS_MT_POSITION_X, ABS_MT_POSITION_Y = 0x2F, 0x35, 0x36
ABS_MT_TRACKING_ID = 0x39
BTN_LEFT, BTN_RIGHT, BTN_MIDDLE = 0x110, 0x111, 0x112
KEY_A = 30

# Touchpad of fake devices: 1000 units wide, 10 units per millimetre.
PAD_WIDTH = 1000


class Fake:
    """One fake device; `send` writes events followed by a frame end."""

    def __init__(self, path):
        self.fd = os.open(path, os.O_WRONLY)

    def close(self):
        os.close(self.fd)

    def send(self, time_us, *events):
        data = b"".join(
            struct.pack("<qqHHi", time_us // 1_000_000, time_us % 1_000_000, kind, code, value)
            for kind, code, value in (*events, (EV_SYN, 0, 0))
        )
        os.write(self.fd, data)


class Pad(Fake):
    """A touchpad; fingers are numbered slots."""

    def __init__(self, path):
        super().__init__(path)
        self.ids = 0

    def down(self, time_us, *fingers):
        """Touch down `(slot, x, y)` fingers in one frame."""
        events = []

        for slot, x, y in fingers:
            self.ids += 1
            events += [
                (EV_ABS, ABS_MT_SLOT, slot),
                (EV_ABS, ABS_MT_TRACKING_ID, self.ids),
                (EV_ABS, ABS_MT_POSITION_X, x),
                (EV_ABS, ABS_MT_POSITION_Y, y),
            ]

        self.send(time_us, *events)

    def move(self, time_us, *fingers):
        """Move `(slot, x, y)` fingers in one frame."""
        events = []

        for slot, x, y in fingers:
            events += [
                (EV_ABS, ABS_MT_SLOT, slot),
                (EV_ABS, ABS_MT_POSITION_X, x),
                (EV_ABS, ABS_MT_POSITION_Y, y),
            ]

        self.send(time_us, *events)

    def up(self, time_us, *slots):
        events = []

        for slot in slots:
            events += [(EV_ABS, ABS_MT_SLOT, slot), (EV_ABS, ABS_MT_TRACKING_ID, -1)]

        self.send(time_us, *events)


@contextmanager
def devices(config, *specs, window=True, outputs=1, size="320x240"):
    """A session with fake devices; yields `(s, client, fakes)`.

    `specs` are `(kind, name)` with kind `touchpad`, `touchscreen`, `mouse` or `keyboard`;
    `fakes` maps each kind to its device. `client` is the logging window.
    """
    with scratch() as directory:
        entries = []

        for kind, name in specs:
            path = directory / f"{kind}-{len(entries)}"
            os.mkfifo(path)
            entries.append(f"{kind}:{name}:{path}")

        env = {"WM_TEST_EVDEV": ",".join(entries)}

        with session("--outputs", str(outputs), "--size", size, env=env, config=config) as s:
            classes = {
                "touchpad": Pad,
                "touchscreen": Pad,
                "mouse": Fake,
                "absolute-mouse": Fake,
                "keyboard": Fake,
                "keyboard-mouse": Fake,
                "tablet": Fake,
                "tablet-pad": Fake,
            }
            fakes = {
                kind: classes[kind](directory / f"{kind}-{index}")
                for index, (kind, _) in enumerate(specs)
            }

            client = None

            if window:
                client = s.process([HELPER, "input"], stderr=sp.PIPE)
                line(client.stderr, rb"^input ready$")

            try:
                yield s, client, fakes
            finally:
                for fake in fakes.values():
                    fake.close()


def lines_until(stream, pattern):
    """Client lines up to and including the first one matching `pattern`."""
    seen = []

    while True:
        text = line(stream, rb".").decode().strip()
        seen.append(text)

        if re.search(pattern, text):
            return seen


def pointer_to_window(client, mouse):
    """Enter the window with the pointer; later motion reports positions."""
    mouse.send(1_000, (EV_REL, REL_X, 1))
    line(client.stderr, rb"^enter$")


def motion(client):
    """The next reported pointer position as `(x, y)`."""
    x, y = line(client.stderr, rb"^motion ").split()[1:]

    return int(x), int(y)
