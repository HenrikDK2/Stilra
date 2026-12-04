"""Share picker flows: real wm and wm-portal, a private D-Bus bus, frame dumps.

Print opens the picker in screenshot mode; keys drive it; pixel probes and
the overlay's own wl_buffer release events are the only synchronization.
"""

import os
import subprocess as sp
import tempfile
import zlib
from contextlib import contextmanager
from pathlib import Path
import struct

from flow_session import BIN, line, session
from session_io import dump_frame

SIZE = (1280, 1024)
BUS_CONFIG = """<busconfig><type>session</type><listen>unix:path={socket}</listen>
<auth>EXTERNAL</auth><policy context="default"><allow send_destination="*" eavesdrop="true"/>
<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>"""

# Layout of the 1120x900 dialog centered on a 1280x1024 output.
DIALOG = (80, 62, 1120, 900)


@contextmanager
def bus():
    """A private session bus; yields its address."""
    with tempfile.TemporaryDirectory(prefix="wm-bus-") as directory:
        path = Path(directory)
        config = path / "bus.conf"
        config.write_text(BUS_CONFIG.format(socket=path / "bus"))
        daemon = sp.Popen(
            ["dbus-daemon", "--config-file", str(config), "--nofork", "--print-address=1"],
            stdout=sp.PIPE,
            start_new_session=True,
        )

        try:
            line(daemon.stdout, b"unix:")
            yield f"unix:path={path / 'bus'}"
        finally:
            daemon.kill()
            daemon.wait()


@contextmanager
def picker_session(config=None, env=None):
    """Headless wm that spawns the real wm-portal on a private bus."""
    portal = str(BIN / "wm-portal")

    with bus() as address:
        environment = {
            "WM_PORTAL": portal,
            "DBUS_SESSION_BUS_ADDRESS": address,
            "WAYLAND_DEBUG": "1",
            "WM_TEST_TIME_SCALE": "100",
            **(env or {}),
        }

        with session("--size", f"{SIZE[0]}x{SIZE[1]}", env=environment, config=config) as s:
            yield s


def released(s):
    """Block until wm consumed the overlay's latest buffer."""
    line(s.wm.stderr, rb"<- wl_buffer@\d+\.release")


def frame(s, name=None):
    """The composed output as (width, height, RGB bytes); saved as PNG in $PICKER_DUMP."""
    ppm = dump_frame(s.fd, s.path / "frame")
    header, data = ppm.split(b"\n255\n", 1)
    assert header == f"P6\n{SIZE[0]} {SIZE[1]}".encode(), header

    if name and os.environ.get("PICKER_DUMP"):
        save_png(Path(os.environ["PICKER_DUMP"]) / f"{name}.png", data)

    return data


def save_png(path, data):
    """PNG of the frame, nearest-neighbor shrunk to 3/4 so it stays under 1000 px wide."""
    width, height = SIZE[0] * 3 // 4, SIZE[1] * 3 // 4
    rows = b""

    for y in range(height):
        start = y * 4 // 3 * SIZE[0] * 3
        line = data[start : start + SIZE[0] * 3]

        # Keep three pixels of every four.
        rows += b"\0" + b"".join(line[i : i + 9] for i in range(0, len(line), 12))

    def chunk(kind, body):
        checksum = zlib.crc32(kind + body)

        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", checksum)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    chunks = chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunks)


def pixel(data, x, y):
    at = (SIZE[0] * y + x) * 3

    return tuple(data[at : at + 3])


def open_picker(s):
    """Print, then wait for the first painted frame to be consumed."""
    s.send("Print")
    released(s)


def picker_open_close():
    with picker_session() as s:
        before = frame(s)
        open_picker(s)
        shown = frame(s, "windows")

        # The 40% scrim darkens the backdrop; the glass dialog differs from it.
        corner = pixel(shown, 4, 4)
        assert corner != pixel(before, 4, 4), "scrim missing"
        assert pixel(shown, 640, 500) != corner, "dialog missing"

        s.send("Escape")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        assert pixel(frame(s), 4, 4) == pixel(before, 4, 4), "overlay left behind"
        s.finish()


# Accent ring pixel of a selected card, from the default dark theme.
ACCENT = (0xF5, 0xA5, 0x24)

# First card of the Windows grid: its thumbnail center and left ring edge.
CARD_THUMB_CENTER = (218, 289)
CARD_RING = (101, 330)


def picker_windows():
    with picker_session() as s:
        s.client(200)
        s.client(90)
        open_picker(s)
        shown = frame(s, "windows-cards")
        assert pixel(shown, *CARD_RING) != ACCENT

        # Pick key 1 selects the first card: accent ring.
        s.send("1")
        released(s)
        assert pixel(frame(s, "windows-selected"), *CARD_RING) == ACCENT

        s.send("Escape")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        s.finish()
