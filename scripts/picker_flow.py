"""Share picker flows: real wm and wm-portal, a private D-Bus bus, frame dumps.

Print opens the picker in screenshot mode; keys drive it; pixel probes and
the overlay's own wl_buffer release events are the only synchronization.
"""

import os
import re
import subprocess as sp
import tempfile
import zlib
from contextlib import contextmanager
from pathlib import Path
import struct

from frame_pixels import Frame
from flow_session import BIN, HELPER, line, session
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


def first_release_of_new_buffer(s):
    """Block until wm consumed the next buffer the portal creates (a new overlay's first paint)."""
    created = line(s.wm.stderr, rb"-> wl_shm_pool@\d+\.create_buffer\(wl_buffer@(\d+)")
    buffer = re.search(rb"create_buffer\(wl_buffer@(\d+)", created).group(1)

    line(s.wm.stderr, rb"<- wl_buffer@" + buffer + rb"\.release")


def frame(s, name=None):
    """The composed output as a Frame; saved as PNG in $PICKER_DUMP."""
    shown = Frame.parse(dump_frame(s.fd, s.path / "frame"))
    assert (shown.width, shown.height) == SIZE, (shown.width, shown.height)

    if name and os.environ.get("PICKER_DUMP"):
        save_png(Path(os.environ["PICKER_DUMP"]) / f"{name}.png", shown.data)

    return shown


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


def pixel(shown, x, y):
    return tuple(shown.pixel(x, y))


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


def pointer(s, *commands):
    """Virtual pointer commands in output coordinates."""
    environment = {**s.env, "WM_BENCH_SIZE": f"{SIZE[0]}x{SIZE[1]}"}

    script = "".join(f"{command}\n" for command in commands).encode()

    sp.run(
        [BIN / "wm-bench", "pointer"],
        input=script,
        env=environment,
        stdout=sp.DEVNULL,
        check=True,
    )


def picker_region():
    """Region tab, Enter draws: the overlay scrims outside the dragged rectangle."""
    with picker_session() as s:
        before = frame(s)
        open_picker(s)
        s.send("ctrl+3")
        released(s)
        s.send("Return")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        first_release_of_new_buffer(s)

        # A composed frame with the scrim proves wm arranged the overlay.
        assert pixel(frame(s), 4, 4) != pixel(before, 4, 4), "overlay not composed"

        # The overlay owns the pointer once it has entered it.
        pointer(s, "move 100 100")
        line(s.wm.stderr, rb"<- wl_pointer@\d+\.enter")
        pointer(s, "button left down", "move 400 300", "button left up")
        line(s.wm.stderr, rb"<- wl_pointer@\d+\.button, \(\d+, \d+, 272, 0\)")

        # Coalesced repaints follow each other; each release is one more frame.
        drawn = frame(s)

        while pixel(drawn, 250, 200) != pixel(before, 250, 200):
            released(s)
            drawn = frame(s, "region")

        # Inside the rectangle stays undimmed; outside carries the scrim.
        assert pixel(drawn, 700, 700) != pixel(before, 700, 700)

        s.send("Return")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        s.finish()
