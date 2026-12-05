"""HDR output captures are tone-mapped SDR: no capture protocol offers HDR."""

import subprocess as sp

from capture_flow import Capture
from flow_session import HELPER, line, session

WIDTH = 320
ROW = 10


def capture_hdr_protocols(mode):
    """A fullscreen 10-bit HDR surface reaches `mode` consumers as 8-bit SDR sRGB."""
    with session("--hdr", "on", config="output {\n peak = 1000\n}\n") as s:
        client = s.process([HELPER, "color-patch-copy"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"patch shown")
        s.send("Super+f")

        capture = Capture(s, mode)
        capture.request()
        _, pixels = capture.frame()
        capture.stop()
        trace = s.finish()

    def pixel(x):
        start = (ROW * WIDTH + x) * 3

        return tuple(pixels[start : start + 3])

    # The grey half is neutral SDR; highlights roll off to SDR white, not black.
    grey = pixel(10)
    assert grey[0] == grey[1] == grey[2] and 100 < grey[0] <= 255, grey
    assert min(pixel(200)) >= grey[0], pixel(200)

    # The capture forced the tone-mapped fallback instead of copying the HDR image through.
    paths = [row[2] for row in trace if row[0] == "hdr-surface"]
    assert "path=fallback" in paths, paths


def capture_hdr_negotiated(open_session=session):
    """A consumer that attaches XRGB2101010 gets the output's PQ pixels; SDR outputs offer none."""
    from color_tuning_flow import PATCH, show_patch

    with open_session("--hdr", "on", config="") as s:
        show_patch(s, "255 255 255")
        capture = Capture(s, "screencopy-hdr")
        line(capture.process.stderr, b"hdr offered true")
        capture.request()
        _, raw = capture.frame()
        dumped = s.frame().pixel(*PATCH)
        capture.stop()
        s.finish()

    start = (PATCH[1] * WIDTH + PATCH[0]) * 6
    codes = tuple(int.from_bytes(raw[start + i : start + i + 2], "little") for i in (0, 2, 4))
    assert codes == dumped, (codes, dumped)

    with session(config="") as s:
        capture = Capture(s, "screencopy-hdr")
        line(capture.process.stderr, b"hdr offered false")
        capture.stop()
        s.finish()


def capture_hdr_image_copy():
    capture_hdr_protocols("capture-shm")


def capture_hdr_screencopy():
    capture_hdr_protocols("screencopy-shm")
