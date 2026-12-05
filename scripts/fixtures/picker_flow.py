"""Share picker flows: real wm and wm-portal, a private D-Bus bus, frame dumps.

Portal requests open the picker; keys drive it; pixel probes and
the overlay's own wl_buffer release events are the only synchronization.
"""

import fcntl
import os
import re
import subprocess as sp
import tempfile
import zlib
from itertools import accumulate
from contextlib import contextmanager
from pathlib import Path
import struct

F_SETPIPE_SZ = 1031  # Linux: grow a pipe buffer

from frame_pixels import Frame
from flow_session import BIN, HELPER, line, session
from policy_flow import ASK, Client
from private_bus import private_bus
from session_io import dump_frame

SIZE = (640, 480)

# An explicit font file skips discovery of the system's thousands of fonts.
FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
FONT_CONFIG = f"panel {{\n    font = {FONT}\n    mono = {FONT}\n}}\n"
BUS_POLICY = """<allow send_destination="*" eavesdrop="true"/>
<allow eavesdrop="true"/><allow own="*"/>"""


@contextmanager
def bus():
    """A private session bus; yields its address."""
    with (
        tempfile.TemporaryDirectory(prefix="wm-bus-") as directory,
        private_bus(Path(directory), policy=BUS_POLICY) as address,
    ):
        yield address


@contextmanager
def picker_session(config=FONT_CONFIG, env=None, size=SIZE, outputs=1):
    """Headless wm that spawns the real wm-portal on a private bus.

    The portal's protocol debug goes to its own FIFO (`s.portal_log`): sharing
    wm's stderr interleaves the two writers mid-line and corrupts matches.
    """
    portal = str(BIN / "wm-portal")

    with bus() as address, tempfile.TemporaryDirectory(prefix="wm-portal-log-") as directory:
        fifo = Path(directory) / "log"
        os.mkfifo(fifo)
        # Read-write open never blocks; the portal's redirect then finds a reader.
        log = open(os.open(fifo, os.O_RDWR), "rb")
        environment = {
            "WM_PORTAL": f'sh -c "WAYLAND_DEBUG=1 exec {portal} 2>{fifo}"',
            "DBUS_SESSION_BUS_ADDRESS": address,
            "WAYLAND_DEBUG": "server",
            "WM_TEST_TIME_SCALE": "100",
            **(env or {}),
        }

        with session(
            "--size",
            f"{size[0]}x{size[1]}",
            "--outputs",
            str(outputs),
            env=environment,
            config=config,
        ) as s:
            s.portal_log = log

            # wm's protocol debug on stderr is read late, if at all: a full 64 KiB pipe blocks
            # wm. Every advertised global lengthens each client's registry dump.
            fcntl.fcntl(s.wm.stderr.fileno(), F_SETPIPE_SZ, 1 << 20)

            # Requests need a portal that owns its bus name.
            line(log, rb"-> wm_share_v1@\d+\.ready")

            yield s


def released(s):
    """Block until wm consumed the overlay's latest buffer."""
    line(s.portal_log, rb"<- wl_buffer@\d+\.release")


def first_release_of_new_buffer(s):
    """Return the ID of the next new buffer after wm consumes it."""
    created = line(s.portal_log, rb"-> wl_shm_pool@\d+\.create_buffer\(wl_buffer@(\d+)")
    buffer = re.search(rb"create_buffer\(wl_buffer@(\d+)", created).group(1)

    line(s.portal_log, rb"<- wl_buffer@" + buffer + rb"\.release")

    return buffer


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


def picker_open_close():
    from portal_overlay_flow import open_picker

    with picker_session() as s:
        before = frame(s)
        open_picker(s)
        shown = frame(s, "windows")

        # The 40% scrim darkens the backdrop; the glass dialog differs from it.
        corner = pixel(shown, 4, 4)
        assert corner != pixel(before, 4, 4), "scrim missing"
        assert pixel(shown, 320, 240) != corner, "dialog missing"

        s.send("Escape")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        assert pixel(frame(s), 4, 4) == pixel(before, 4, 4), "overlay left behind"
        s.finish()


def picker_buffer_expiry():
    from portal_overlay_flow import request_picker

    with picker_session(size=(1280, 1024), env={"WM_TEST_TIME_SCALE": "200"}) as s:
        request_picker(s)
        buffer = first_release_of_new_buffer(s)
        s.send("Escape")
        line(s.portal_log, rb"zwlr_layer_surface_v1@\d+\.destroy")

        request_picker(s, index=1)
        release_or_expiry = rb"wl_buffer@" + buffer + rb"\.(release|destroy)"
        first = line(s.portal_log, release_or_expiry)
        assert b".release" in first, "quick reopen did not reuse the buffer"

        s.send("Escape")
        line(s.portal_log, rb"<- wl_display@1\.delete_id, \(" + buffer + rb"\)")
        s.finish()


# Accent ring pixel of a selected card, from the default dark theme.
ACCENT = (0xF5, 0xA5, 0x24)

# Left ring edge of the first Windows card.
CARD_RING = (24, 175)


def picker_windows():
    from portal_overlay_flow import open_picker

    with picker_session() as s:
        s.client(200)
        s.client(90)
        open_picker(s, screenshot=True)
        shown = frame(s, "windows-cards")
        assert pixel(shown, *CARD_RING) != ACCENT

        # Pick key 1 selects the first card: accent ring.
        s.send("1")
        selected = frame(s)

        # Each repaint ends in a release; stop at the one that shows the selection.
        while pixel(selected, *CARD_RING) != ACCENT:
            released(s)
            selected = frame(s, "windows-selected")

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
    from portal_overlay_flow import open_picker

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
        line(s.portal_log, rb"<- wl_pointer@\d+\.enter")
        pointer(s, "button left down", "move 400 300", "button left up")
        line(s.portal_log, rb"<- wl_pointer@\d+\.button, \(\d+, \d+, 272, 0\)")

        # Coalesced repaints follow each other; each release is one more frame.
        drawn = frame(s)

        while pixel(drawn, 250, 200) != pixel(before, 250, 200):
            released(s)
            drawn = frame(s, "region")

        # Inside the rectangle stays undimmed; outside carries the scrim.
        assert pixel(drawn, 620, 300) != pixel(before, 620, 300)

        s.send("Return")
        line(s.wm.stderr, rb"<- zwlr_layer_surface_v1@\d+\.destroy")
        s.finish()


def read_png(path):
    """Width, height and RGB bytes of an 8-bit truecolor PNG with any row filters."""
    data = Path(path).read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", data[:8]
    chunks, at = {}, 8

    while at < len(data):
        size, kind = struct.unpack(">I4s", data[at : at + 8])
        chunks.setdefault(kind, b"")
        chunks[kind] += data[at + 8 : at + 8 + size]
        assert struct.unpack(">I", data[at + 8 + size : at + 12 + size])[0] == zlib.crc32(
            kind + data[at + 8 : at + 8 + size]
        )
        at += 12 + size

    width, height, depth, color = struct.unpack(">IIBB", chunks[b"IHDR"][:10])
    assert (depth, color) == (8, 2), (depth, color)
    raw, stride, rows = zlib.decompress(chunks[b"IDAT"]), width * 3, []
    above = bytes(stride)

    for y in range(height):
        kind, row = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1 :][:stride])

        if kind == 1:
            row = sub_filter(row)
        elif kind == 2:
            row = up_filter(row, above)
        elif kind == 3:
            average_filter(row, above)
        elif kind == 4:
            paeth_filter(row, above)
        elif kind != 0:
            raise AssertionError(f"PNG filter {kind}")

        rows.append(bytes(row))
        above = row

    return width, height, b"".join(rows)


def sub_filter(row):
    """Row with each byte plus the one a pixel to its left (running sum per channel)."""
    out = bytearray(len(row))

    for channel in range(3):
        out[channel::3] = bytes(v & 255 for v in accumulate(row[channel::3]))

    return out


def up_filter(row, above):
    """Row plus the row above, per byte modulo 256, on whole integers."""
    low, high = int.from_bytes(b"\x7f" * len(row)), int.from_bytes(b"\x80" * len(row))
    left, up = int.from_bytes(row), int.from_bytes(above)
    total = ((left & low) + (up & low)) ^ ((left ^ up) & high)

    return bytearray(total.to_bytes(len(row)))


def average_filter(row, above):
    """Adds the mean of the left and upper byte to each byte, in place."""
    for i in range(len(row)):
        left = row[i - 3] if i >= 3 else 0
        row[i] = (row[i] + (left + above[i]) // 2) & 255


def paeth_filter(row, above):
    """Adds the Paeth predictor (nearest of left, up, corner) to each byte, in place.

    Inlined: this runs per byte of every row, and call overhead dominates otherwise.
    """
    for i in range(len(row)):
        left, corner = (row[i - 3], above[i - 3]) if i >= 3 else (0, 0)
        up = above[i]
        from_left = abs(up - corner)
        from_up = abs(left - corner)
        from_corner = abs(left + up - 2 * corner)

        if from_left <= from_up and from_left <= from_corner:
            guess = left
        elif from_up <= from_corner:
            guess = up
        else:
            guess = corner

        row[i] = (row[i] + guess) & 255


# Columns the panel may cover when it appears after the first frame.
PANEL_STRIP = 100


def picker_screenshot():
    """Request a screenshot of the first screen and verify the saved PNG."""
    from portal_overlay_flow import open_picker

    with tempfile.TemporaryDirectory(prefix="wm-shots-") as pictures:
        with picker_session(env={"XDG_PICTURES_DIR": pictures, "WAYLAND_DEBUG": None}) as s:
            before = frame(s)
            listener = s.process([HELPER, "control-ext", "listen"], stderr=sp.PIPE)
            line(listener.stderr, b"control ready")
            open_picker(s, screenshot=True)
            s.send("ctrl+1")
            released(s)
            s.send("1")
            released(s)
            s.send("Return")

            # The still session of the choice ends once the file is written.
            line(s.portal_log, rb"-> wm_share_v1@\d+\.still_source")
            line(s.portal_log, rb"-> wm_share_session_v1@\d+\.stop")

            # The request also asked for a clipboard copy.
            line(listener.stderr, b"control selection image/png png")
            saved = list((Path(pictures) / "Screenshots").glob("Screenshot from *.png"))
            assert len(saved) == 1, saved
            stamp = r"Screenshot from \d{4}-\d\d-\d\d \d\d-\d\d-\d\d\.png"
            assert re.fullmatch(stamp, saved[0].name), saved[0]
            width, height, rgb = read_png(saved[0])
            assert (width, height) == SIZE, (width, height)

            # Right of the panel strip the file is the bare desktop: no scrim, no dialog.
            row, strip = SIZE[0] * 3, PANEL_STRIP * 3

            for y in range(SIZE[1]):
                start = y * row + strip
                assert rgb[start : y * row + row] == bytes(before.data[start : y * row + row]), y

            s.finish()


# Allow button of the consent dialog (560x330 centered in 640x480): its left padding.
ALLOW = (470, 363)


def ask_for_frame(s, name):
    """A direct capture client asks; returns once the consent dialog is on screen."""
    client = Client(s, "policy-ext")
    client.send("s")
    client.expect("session 0 ready")
    client.send("f 0")
    client.expect("frame 0 requested")
    released(s)

    return client


def picker_consent():
    """Consent dialog: Allow arms after a delay and lets frames through; Enter denies."""
    with picker_session(env=ASK) as s:
        before = frame(s)
        allowed = ask_for_frame(s, "allow")
        shown = frame(s, "consent")
        assert pixel(shown, 4, 4) != pixel(before, 4, 4), "scrim missing"
        assert pixel(shown, 320, 240) != pixel(shown, 4, 4), "dialog missing"

        # Allow stays disabled until the arming timer fires; each repaint ends in a release.
        while pixel(shown, *ALLOW) != ACCENT:
            released(s)
            shown = frame(s)

        s.send("Tab", "Return")
        allowed.expect("frame 0 ready")
        allowed.exit()

        denied = ask_for_frame(s, "deny")
        s.send("Return")
        denied.expect("session 0 stopped")
        denied.exit()
        trace = s.finish()

    assert any(row[0] == "capture-stop" and "reason=denied" in row for row in trace), trace
