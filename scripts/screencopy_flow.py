"""Output capture flows over wlr-screencopy v3."""

from capture_flow import FULL, Capture, background, udmabuf
from flow_session import line, session

WIDTH = 320


class Screencopy(Capture):
    """A wlr-screencopy client stepped one frame at a time."""

    def request(self, command="f"):
        self.process.stdin.write(f"{command}\n".encode())
        self.process.stdin.flush()
        line(self.process.stderr, b"capture requested")

    def use_buffer(self, number):
        """Later copies go into buffer `number`; buffers keep their own damage."""
        self.process.stdin.write(f"s {number}\n".encode())
        self.process.stdin.flush()


def crop(pixels, x, y, w, h):
    """The `w`x`h` rows of RGB `pixels` that start at output pixel `x`,`y`."""
    rows = []

    for row in range(h):
        start = ((y + row) * WIDTH + x) * 3
        rows.append(pixels[start : start + w * 3])

    return b"".join(rows)


def frames(mode):
    """Full first frame, then damage-only frames; plain copy is always whole and has no damage."""
    with session() as s:
        patch = background(s, 40)
        capture = Screencopy(s, mode)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        assert pixels == s.pixels()

        capture.request()
        patch(32, 16, 64, 48, 200)
        rects, pixels = capture.frame()
        assert rects == "32,16,64,48", rects
        assert pixels == s.pixels()
        assert pixels[(20 * WIDTH + 40) * 3] == 200

        # Plain copy does not wait for damage and reports none.
        capture.request("c")
        rects, pixels = capture.frame()
        assert rects == "", rects
        assert pixels == s.pixels()

        capture.stop()
        trace = s.finish()

    events = [row for row in trace if row[0].startswith("capture-")]
    kind = "mod=0x0" if mode == "screencopy-dmabuf" else "mod=shm"
    assert events[0][:2] == ["capture-session", "id=1"], events
    assert ["capture-format", "id=1", "fmt=XR24", "max=320x240", kind] in events, events
    delivered = [row[1:5] for row in events if row[0] == "capture-frame"]
    assert delivered == [
        ["id=1", "seq=1", "rects=1", "crop=320x240"],
        ["id=1", "seq=2", "rects=1", "crop=320x240"],
        ["id=1", "seq=3", "rects=1", "crop=320x240"],
    ], delivered
    assert events[-1] == ["capture-stop", "id=1", "reason=client"], events


def screencopy_shm():
    frames("screencopy-shm")


def screencopy_dmabuf():
    if udmabuf():
        frames("screencopy-dmabuf")


def screencopy_damage():
    """Damage is tracked per client buffer: each is brought up to date from what it last held."""
    with session() as s:
        patch = background(s, 40)
        capture = Screencopy(s, "screencopy-shm")
        capture.request()
        assert capture.frame()[0] == FULL

        patch(0, 0, 16, 16, 90)
        capture.request()
        assert capture.frame()[0] == "0,0,16,16"

        # A buffer never written is fully damaged.
        capture.use_buffer(1)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        assert pixels == s.pixels()

        patch(64, 64, 16, 16, 120)
        capture.use_buffer(0)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == "64,64,16,16", rects
        assert pixels == s.pixels()

        # Buffer 1 missed the patch that buffer 0 just received.
        patch(128, 32, 16, 16, 160)
        capture.use_buffer(1)
        capture.request()
        rects, pixels = capture.frame()
        assert sorted(rects.split(";")) == ["128,32,16,16", "64,64,16,16"], rects
        assert pixels == s.pixels()

        # Nothing changed since either buffer was written: the copy waits.
        capture.request()
        trace = s.finish()

    assert ["capture-idle", "id=1"] in trace, trace


def screencopy_region():
    """A region buffer holds the cropped output; damage is clipped and shifted into it."""
    with session() as s:
        patch = background(s, 40)
        capture = Screencopy(s, "screencopy-shm")
        region = "r 32 16 64 48"
        capture.request(region)
        rects, pixels = capture.frame()
        assert rects == "0,0,64,48", rects
        assert pixels == crop(s.pixels(), 32, 16, 64, 48)

        # Damage outside the region leaves it waiting; damage inside completes it.
        capture.request(region)
        patch(0, 0, 10, 10, 70)
        patch(40, 20, 16, 16, 210)
        rects, pixels = capture.frame()
        assert rects == "8,4,16,16", rects
        assert pixels == crop(s.pixels(), 32, 16, 64, 48)

        # A region reaching past the output is clipped to it.
        capture.request("r 300 200 100 100")
        rects, pixels = capture.frame()
        assert rects == "0,0,20,40", rects
        assert pixels == crop(s.pixels(), 300, 200, 20, 40)

        capture.request("r 600 600 10 10")
        line(capture.process.stderr, b"capture failed")
        capture.stop()
        trace = s.finish()

    sizes = [row[4] for row in trace if row[0] == "capture-frame"]
    assert sizes == ["crop=64x48", "crop=64x48", "crop=20x40"], sizes


def screencopy_invalid():
    """A buffer that does not fit the frame is a protocol error."""
    with session() as s:
        background(s, 40)
        capture = Screencopy(s, "screencopy-small")
        capture.process.stdin.write(b"f\n")
        capture.process.stdin.flush()
        assert capture.process.wait() != 0
        assert b"does not fit" in capture.process.stderr.read()
        s.finish()
