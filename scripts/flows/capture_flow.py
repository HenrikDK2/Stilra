"""Output capture flows over ext-image-copy-capture-v1."""

import fcntl
import os
import struct
import subprocess as sp
from pathlib import Path

from flow_session import HELPER, line, session
from session_io import dump_frame

FULL = "0,0,320,240"


class Capture:
    """A capture client stepped one frame at a time."""

    def __init__(self, s, mode="capture-shm", stdout=None, size="320 240", output=0):
        self.out = s.path / "captured"
        self.process = s.process(
            [HELPER, mode, str(self.out)],
            stdin=sp.PIPE,
            stdout=stdout,
            stderr=sp.PIPE,
            env={"WM_TEST_CAPTURE_OUTPUT": str(output)},
        )
        line(self.process.stderr, f"capture ready {size}".encode())

    def request(self):
        self.process.stdin.write(b"f\n")
        self.process.stdin.flush()
        line(self.process.stderr, b"capture requested")

    def frame(self):
        """Wait for the next delivered frame; returns its damage rectangles and RGB pixels."""
        report = line(self.process.stderr, b"captured ").decode().split()
        return report[2].removeprefix("rects="), self.out.read_bytes()

    def stop(self):
        self.process.stdin.write(b"x\n")
        self.process.stdin.flush()
        assert self.process.wait() == 0


def background(s, color):
    """A background layer client whose rectangles change on request."""
    client = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
    line(client.stderr, b"background ready")

    def patch(x, y, w, h, value):
        client.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
        client.stdin.flush()
        line(client.stderr, b"patch shown")

    patch(0, 0, 320, 240, color)

    return patch


def assert_damage_pair(s, make_capture):
    """Check full and patched RGB frames, then return the live capture client."""
    patch = background(s, 40)
    capture = make_capture()
    capture.request()
    rects, pixels = capture.frame()
    assert rects == FULL, rects
    assert pixels == s.pixels()

    capture.request()
    patch(32, 16, 64, 48, 200)
    rects, pixels = capture.frame()
    assert rects == "32,16,64,48", rects
    assert pixels == s.pixels()
    assert pixels[(20 * 320 + 40) * 3] == 200

    return capture


def frames(mode, open_session=session):
    """Full first frame, then damage-only frames; pixels equal the composed frame."""
    with open_session() as s:
        capture = assert_damage_pair(s, lambda: Capture(s, mode))

        # Nothing changed since the last frame: the capture waits.
        capture.request()
        trace = s.finish()

    events = [row for row in trace if row[0].startswith("capture-")]
    kind = "mod=0x0" if mode.startswith("capture-dmabuf") else "mod=shm"
    assert events[0][:2] == ["capture-session", "id=1"], events
    assert ["capture-format", "id=1", "fmt=XR24", "max=320x240", kind] in events, events
    delivered = [row[1:5] for row in events if row[0] == "capture-frame"]
    assert delivered == [
        ["id=1", "seq=1", "rects=1", "crop=320x240"],
        ["id=1", "seq=2", "rects=1", "crop=320x240"],
    ], delivered
    assert events[-1] == ["capture-idle", "id=1"], events


def capture_shm():
    frames("capture-shm")


def capture_sealed():
    frames("capture-sealed")


def capture_truncate():
    """A client shrinks its shm pool under a capture: wm survives the copy's
    fault, fails the frame and stops the session with reason error."""
    with session() as s:
        patch = background(s, 40)
        capture = Capture(s, "capture-truncate")
        capture.request()
        rects, _ = capture.frame()
        assert rects == FULL, rects

        capture.process.stdin.write(b"t\n")
        capture.process.stdin.flush()
        line(capture.process.stderr, b"truncated")

        # Pending damage: the next capture copies at once, into the shrunk pool.
        patch(0, 0, 320, 240, 90)
        capture.request()
        line(capture.process.stderr, b"capture failed")
        capture.stop()
        trace = s.finish()

    assert ["capture-stop", "id=1", "reason=error"] in trace, trace


def capture_constraints():
    """A buffer below the advertised size fails with buffer_constraints; the session goes on."""
    with session() as s:
        background(s, 40)
        capture = Capture(s, "capture-small")
        capture.request()
        line(capture.process.stderr, b"capture failed 1")
        capture.request()
        line(capture.process.stderr, b"capture failed 1")
        capture.stop()
        trace = s.finish()

    assert not [row for row in trace if row[0] == "capture-frame"], trace
    assert ["capture-stop", "id=1", "reason=client"] in trace


def udmabuf():
    if os.access("/dev/udmabuf", os.R_OK | os.W_OK):
        return True

    print("SKIP capture dma-buf: /dev/udmabuf unavailable", flush=True)

    return False


def capture_dmabuf():
    if udmabuf():
        frames("capture-dmabuf")


def capture_direct():
    """A direct-presented fullscreen window composes while it is captured."""
    with session() as s:
        s.client(95, "fullscreen-initial")
        assert s.pixels() == bytes([95]) * (320 * 240 * 3)
        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        assert pixels == bytes([95]) * (320 * 240 * 3)
        capture.stop()
        s.pixels((16, 16, 95))
        trace = s.finish()

    paths = [row[1] for row in trace if row[0] == "present"]
    assert paths == ["path=compose", "path=direct", "path=compose"], paths
    assert ["capture-stop", "id=1", "reason=client"] in trace


def pq(srgb, white=203):
    """10-bit PQ code of an 8-bit sRGB grey shown at `white` nits reference white."""
    c = srgb / 255
    linear = c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4
    y = (linear * white / 10000) ** (2610 / 16384)
    e = ((3424 / 4096 + 2413 / 128 * y) / (1 + 2392 / 128 * y)) ** (2523 / 32)

    return round(e * 1023)


def capture_hdr():
    """A 10-bit fullscreen HDR surface under output capture streams the tone-mapped SDR image."""
    with session("--hdr", "on", config="") as s:
        client = s.process([HELPER, "color-patch-copy"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"patch shown")
        s.send("Super+f")
        dump_frame(s.fd, s.path / "frame")
        capture = Capture(s)
        capture.request()
        rects, pixels = capture.frame()
        shown = dump_frame(s.fd, s.path / "frame").split(b"\n1023\n", 1)[1]

        # Output-sized commits under capture keep the fallback image; none
        # may restart path planning or a full reconversion.
        for _ in range(2):
            capture.request()
            client.stdin.write(b"frame\n")
            client.stdin.flush()
            line(client.stderr, b"patch shown")
            capture.frame()

        capture.stop()
        dump_frame(s.fd, s.path / "frame")
        trace = s.finish()

    assert rects == FULL, rects
    # The left half is a reference-white grey; the output shows the captured SDR pixel.
    grey = pixels[(10 * 320 + 10) * 3]
    assert pixels[(10 * 320 + 10) * 3 : (10 * 320 + 11) * 3] == bytes([grey]) * 3
    assert all(
        abs(n - pq(grey)) <= 1 for n in struct.unpack_from(">3H", shown, (320 * 10 + 10) * 6)
    )
    paths = [row[2] for row in trace if row[0] == "hdr-surface"]
    assert paths[-3:] == ["path=copy", "path=fallback", "path=copy"], paths


def capture_busy():
    """A dma-buf a consumer still holds is skipped, never waited on; it fills once released."""
    if not udmabuf():
        return

    path = next(
        (
            p
            for p in (Path("/dev/sw_sync"), Path("/sys/kernel/debug/sync/sw_sync"))
            if os.access(p, os.R_OK | os.W_OK)
        ),
        None,
    )

    if path is None:
        print("SKIP capture busy: sw_sync unavailable", flush=True)
        return

    with path.open("r+b", buffering=0) as timeline, session() as s:
        request = bytearray(struct.pack("I32si", 1, b"wm-capture", -1))
        fcntl.ioctl(timeline, 0xC0285700, request)
        fence = struct.unpack_from("i", request, 36)[0]

        try:
            capture = Capture(s, "capture-dmabuf-fence", stdout=fence)
        finally:
            os.close(fence)

        capture.request()
        # The compositor keeps serving while the buffer is busy.
        s.pixels()
        fcntl.ioctl(timeline, 0x40045701, struct.pack("I", 1))
        rects, pixels = capture.frame()
        assert rects == FULL, rects
        assert pixels == s.pixels()
        trace = s.finish()

    assert ["capture-skip", "id=1", "reason=busy"] in trace, trace
