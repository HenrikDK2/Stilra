"""Window capture flows: toplevel image capture sources over ext-image-copy-capture-v1."""

import subprocess as sp

from flow_session import HELPER, line, session

WIDTH = 320
HEIGHT = 240
FULL = f"0,0,{WIDTH},{HEIGHT}"
CHILD = (8, 8, 32, 32, 220)


class SharedWindow:
    """The window client: a toplevel with one subsurface, patched on request."""

    def __init__(self, s, color, plain=False, size=(WIDTH, HEIGHT)):
        shape = "plain" if plain else "sub"
        args = [HELPER, "shared-window", "shared", str(color), shape, "{}x{}".format(*size)]
        self.process = s.process(args, stdin=sp.PIPE, stderr=sp.PIPE)
        line(self.process.stderr, b"window ready")
        self.image = Image(color, *size)

        if not plain:
            self.image.paint(*CHILD)

    def patch(self, x, y, w, h, value):
        """Commit a patch; returns once the commit reached wm (its frame callback may wait)."""
        self.process.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
        self.process.stdin.flush()
        line(self.process.stderr, b"patch committed")
        self.image.paint(x, y, w, h, value)

    def frame_done(self):
        line(self.process.stderr, b"frame done")

    def close(self):
        self.process.stdin.write(b"q\n")
        self.process.stdin.flush()
        assert self.process.wait() == 0


class Image:
    """Expected window pixels as raw RGB."""

    def __init__(self, color, width=WIDTH, height=HEIGHT):
        self.width = width
        self.data = bytearray([color] * width * height * 3)

    def paint(self, x, y, w, h, value):
        for row in range(y, y + h):
            start = (row * self.width + x) * 3
            self.data[start : start + w * 3] = bytes([value] * w * 3)


class WindowCapture:
    """A capture client on the toplevel with `app_id`, stepped one frame at a time."""

    def __init__(self, s, size=(WIDTH, HEIGHT), mode="capture-window"):
        self.out = s.path / "captured"
        self.process = s.process(
            [HELPER, mode, str(self.out), "shared"], stdin=sp.PIPE, stderr=sp.PIPE
        )
        line(self.process.stderr, "capture ready {} {}".format(*size).encode())

    def request(self):
        self.process.stdin.write(b"f\n")
        self.process.stdin.flush()
        line(self.process.stderr, b"capture requested")

    def frame(self):
        """Wait for the next delivered frame; returns its damage rectangles and RGB pixels."""
        report = line(self.process.stderr, b"captured ").decode().split()
        return report[2].removeprefix("rects="), self.out.read_bytes()

    def failed(self):
        return line(self.process.stderr, b"capture failed ").decode().split()[2]

    def stop(self):
        self.process.stdin.write(b"x\n")
        self.process.stdin.flush()
        assert self.process.wait() == 0


def capture_events(trace):
    return [row for row in trace if row[0].startswith("capture-")]


def capture_window():
    """Covered window: its own pixels, not the cover's; damage-only frames; subsurface included."""
    with session() as s:
        window = SharedWindow(s, 60)

        # A float opens over the window's top left corner, subsurface included.
        s.client(120, "float")
        capture = WindowCapture(s)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL
        assert pixels == bytes(window.image.data)

        capture.request()
        window.patch(44, 20, 30, 20, 30)
        rects, pixels = capture.frame()
        assert rects == "44,20,30,20"
        assert pixels == bytes(window.image.data)

        # The output still shows the float over the patch.
        s.pixels((50, 30, 120), (20, 20, 120))

        # Nothing changed: the frame waits.
        capture.request()
        trace = s.finish()

    events = capture_events(trace)
    assert events[0][:2] == ["capture-session", "id=1"], events
    assert events[0][2].startswith("src=toplevel:") and events[0][3] == "via=direct", events
    assert ["capture-format", "id=1", "fmt=XR24", f"max={WIDTH}x{HEIGHT}", "mod=shm"] in events
    frames = [row[1:5] for row in events if row[0] == "capture-frame"]
    assert frames == [
        ["id=1", "seq=1", "rects=1", f"crop={WIDTH}x{HEIGHT}"],
        ["id=1", "seq=2", "rects=1", f"crop={WIDTH}x{HEIGHT}"],
    ], frames
    assert ["capture-idle", "id=1"] in events


def capture_window_hidden():
    """Window on another workspace keeps streaming; its frame callbacks follow the stream."""
    with session() as s:
        window = SharedWindow(s, 60)
        capture = WindowCapture(s)
        capture.request()
        capture.frame()

        s.send("Super+2")
        shown = s.pixels()
        at = (320 * 60 + 80) * 3
        assert shown[at : at + 3] != bytes([60] * 3), "window still shown"

        # Hidden: the callback fires with the capture frame that holds the commit.
        capture.request()
        window.patch(40, 50, 60, 10, 200)
        rects, pixels = capture.frame()
        window.frame_done()
        assert rects == "40,50,60,10"
        assert pixels == bytes(window.image.data)

        capture.request()
        window.patch(0, 100, 10, 10, 90)
        _, pixels = capture.frame()
        window.frame_done()
        assert pixels == bytes(window.image.data)
        capture.stop()
        trace = s.finish()

    frames = [row for row in capture_events(trace) if row[0] == "capture-frame"]
    assert len(frames) == 3, frames
    assert not [row for row in trace if row[0] == "presentation-discarded"], trace


def capture_window_gone():
    """A window smaller than the output; closing it stops with reason source-gone."""
    with session() as s:
        window = SharedWindow(s, 60, size=(160, 120))
        capture = WindowCapture(s, size=(160, 120))

        # The client's first damage hint exceeds the output; the frame stays in the window.
        capture.request()
        rects, pixels = capture.frame()
        assert rects == "0,0,160,120"
        assert pixels == bytes(window.image.data)
        capture.request()
        window.close()
        assert capture.failed() == "2"
        capture.stop()
        trace = s.finish()

    events = capture_events(trace)
    assert events[-1] == ["capture-stop", "id=1", "reason=source-gone"], events


def capture_window_shown():
    """Top opaque window imports straight into the output frame; capture reads it there."""
    with session() as s:
        window = SharedWindow(s, 60, plain=True)
        capture = WindowCapture(s)
        capture.request()
        _, pixels = capture.frame()
        assert pixels == bytes(window.image.data)

        capture.request()
        window.patch(100, 100, 20, 20, 150)
        rects, pixels = capture.frame()
        assert rects == "100,100,20,20"
        assert pixels == bytes(window.image.data)
        s.pixels((110, 110, 150))

        # Fullscreen and unclipped: the frame holds the whole window.
        s.send("Super+f")
        capture.request()
        window.patch(10, 200, 40, 30, 180)
        _, pixels = capture.frame()
        assert pixels == bytes(window.image.data)
        capture.stop()
        s.finish()
