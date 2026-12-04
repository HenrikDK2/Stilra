"""Cursor capture flows: the sprite embedded into output frames, and cursor sessions."""

import subprocess as sp

from capture_flow import FULL, Capture, background
from capture_window_flow import SharedWindow, WindowCapture
from flow_session import BIN, HELPER, line, session

# The arrow sprite: 10x20, tip at the hotspot; row y is opaque for x <= y // 2,
# black on the outline (x == 0 or x == y // 2), white inside.
SPRITE_W, SPRITE_H = 10, 20


def sprite(x, y):
    """Sprite grey at sprite pixel (x, y), or None where it is transparent."""
    last = y // 2

    if x > last:
        return None

    return 0 if x in (0, last) else 255


def move(s, x, y):
    sp.run(
        [BIN / "wm-bench", "pointer", "move", str(x), str(y)],
        env=s.env,
        stdout=sp.DEVNULL,
        check=True,
    )


def expected(base, at):
    """`base` RGB frame with the sprite drawn with its hotspot at `at`."""
    pixels = bytearray(base)

    for y in range(SPRITE_H):
        for x in range(SPRITE_W):
            grey = sprite(x, y)
            px, py = at[0] + x, at[1] + y

            if grey is not None and px < 320 and py < 240:
                offset = (py * 320 + px) * 3
                pixels[offset : offset + 3] = bytes([grey] * 3)

    return bytes(pixels)


def capture_cursor():
    """Embedded cursor: drawn over the frame; pointer-only motion sends old + new rects."""
    with session() as s:
        background(s, 40)
        move(s, 100, 50)
        capture = Capture(s, "capture-cursor")
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        composed = s.pixels()
        assert pixels == expected(composed, (100, 50))

        # The on-screen frame never holds the cursor.
        assert composed == bytes([40]) * (320 * 240 * 3)

        # Pointer-only motion: a cursor-only frame, old and new sprite rectangles.
        capture.request()
        move(s, 200, 100)
        rects, pixels = capture.frame()
        assert rects == "100,50,10,20;200,100,10,20", rects
        assert pixels == expected(composed, (200, 100))

        # The sprite clips at the output edge.
        capture.request()
        move(s, 315, 230)
        rects, pixels = capture.frame()
        assert rects == "200,100,10,20;315,230,5,10", rects
        assert pixels == expected(composed, (315, 230))

        # No motion and no damage: the capture waits.
        capture.request()
        trace = s.finish()

    delivered = [row[3] for row in trace if row[0] == "capture-frame"]
    assert delivered == ["rects=1", "rects=2", "rects=2"], delivered
    assert [row for row in trace if row[0].startswith("capture-")][-1][0] == "capture-idle"

    # Cursor-only frames compose nothing.
    first = next(i for i, row in enumerate(trace) if row[0] == "capture-frame")
    assert not [row for row in trace[first:] if row[0] == "frame"], trace[first:]


def capture_cursor_session():
    """Cursor session: enter, hotspot and coalesced positions; the sprite as ARGB8888."""
    with session() as s:
        s.client(95, "fullscreen-initial")
        move(s, 30, 40)
        out = s.path / "cursor"
        client = s.process([HELPER, "cursor-session", str(out)], stdin=sp.PIPE, stderr=sp.PIPE)

        def command(text):
            client.stdin.write(f"{text}\n".encode())
            client.stdin.flush()

        # Cursor events may arrive in the same dispatch as the buffer constraints.
        command("w 30 40")
        reported = [line(client.stderr, b"^cursor ").strip() for _ in range(4)]
        events = [row for row in reported if row != b"cursor ready 10 20"]
        assert len(events) == 3, reported
        assert events == [b"cursor enter", b"cursor hotspot 0 0", b"cursor position 30 40"], events

        move(s, 120, 90)
        command("w 120 90")
        line(client.stderr, b"cursor position 120 90")

        command("f")
        report = line(client.stderr, b"captured 1 ").decode().split()
        assert report[2] == "rects=0,0,10,20", report
        image = out.read_bytes()

        for y in range(SPRITE_H):
            for x in range(SPRITE_W):
                grey = sprite(x, y)
                at = (y * SPRITE_W + x) * 4
                want = bytes([0, 0, 0, 0]) if grey is None else bytes([grey] * 3 + [255])
                assert image[at : at + 4] == want, (x, y, image[at : at + 4])

        command("x")
        assert client.wait() == 0
        trace = s.finish()

    formats = [row for row in trace if row[0] == "capture-format"]
    assert formats == [["capture-format", "id=2", "fmt=AR24", "max=10x20", "mod=shm"]], formats

    # A cursor session alone reads no output pixels: direct scanout stays on.
    paths = [row[1] for row in trace if row[0] == "present"]
    assert paths[-1] == "path=direct", paths
    start = next(i for i, row in enumerate(trace) if row[0] == "capture-session")
    assert not [row for row in trace[start:] if row[:2] == ["present", "path=compose"]]


def capture_window_cursor():
    """Window capture embeds the cursor while the pointer is over the shown window."""
    with session() as s:
        window = SharedWindow(s, 60, plain=True)

        # Fullscreen: the window's buffer origin is the output origin.
        s.send("Super+f")
        s.pixels((0, 0, 60))
        move(s, 100, 50)
        capture = WindowCapture(s, mode="capture-window-cursor")
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        assert pixels == expected(window.image.data, (100, 50))

        # Pointer-only motion: old and new sprite rectangles.
        capture.request()
        move(s, 200, 100)
        rects, pixels = capture.frame()
        assert rects == "100,50,10,20;200,100,10,20", rects
        assert pixels == expected(window.image.data, (200, 100))

        # On another workspace the pointer is not over the window: the sprite goes.
        s.send("Super+2")
        capture.request()
        rects, pixels = capture.frame()
        assert rects == "200,100,10,20", rects
        assert pixels == bytes(window.image.data)
        capture.stop()
        s.finish()


def capture_cursor_session_window():
    """A cursor session on a toplevel reports the pointer relative to the window."""
    with session() as s:
        SharedWindow(s, 60, plain=True)
        s.send("Super+f")
        s.pixels((0, 0, 60))
        move(s, 30, 40)
        out = s.path / "cursor"
        args = [HELPER, "cursor-session", str(out), "shared"]
        client = s.process(args, stdin=sp.PIPE, stderr=sp.PIPE)

        def command(text):
            client.stdin.write(f"{text}\n".encode())
            client.stdin.flush()

        command("w 30 40")
        reported = [line(client.stderr, b"^cursor ").strip() for _ in range(4)]
        events = [row for row in reported if row != b"cursor ready 10 20"]
        assert events == [b"cursor enter", b"cursor hotspot 0 0", b"cursor position 30 40"], events

        # Another workspace hides the window: the pointer leaves it.
        s.send("Super+2")
        command("l")
        line(client.stderr, b"^cursor leave")
        command("x")
        assert client.wait() == 0
        s.finish()
