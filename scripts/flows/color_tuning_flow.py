"""Verify per-output color tuning on the headless PQ output: vividness and brightness."""

import subprocess as sp

from flow_session import HELPER, line, session

PATCH = (17, 21)


def pq_code(nits):
    """10-bit SMPTE ST 2084 code of an absolute luminance."""
    power = (nits / 10000) ** (2610 / 16384)
    signal = ((3424 / 4096 + 2413 / 128 * power) / (1 + 2392 / 128 * power)) ** (2523 / 32)

    return signal * 1023


def patch_surface(s):
    bg = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
    line(bg.stderr, b"background ready")

    return bg


def show_patch(s, color, surface=None):
    surface = patch_surface(s) if surface is None else surface
    surface.stdin.write(f"{PATCH[0]} {PATCH[1]} 3 2 {color}\n".encode())
    surface.stdin.flush()
    line(surface.stderr, b"patch shown")


def assert_codes(frame, expected, tolerance=2):
    got = frame.pixel(*PATCH)
    assert all(abs(g - e) <= tolerance for g, e in zip(got, expected)), (got, expected)


def reconfigure(s, text):
    (s.path / "config/stilra/config").write_text(text)
    line(s.wm.stderr, b"^config ok$")


def color_vividness():
    # Colorimetric sRGB red in BT.2020: 0.6274, 0.0691, 0.0164 of white.
    colorimetric = [pq_code(203 * share) for share in (0.6274, 0.0691, 0.0164)]
    stretched = [pq_code(203), 0, 0]

    with session("--hdr", "on", config="") as s:
        show_patch(s, "255 0 0")
        assert_codes(s.frame(), colorimetric)

        reconfigure(s, "output {\n vividness = 100%\n}\n")
        assert_codes(s.frame(), stretched)

        # Halfway between the two gamuts.
        reconfigure(s, "output {\n vividness = 50\n}\n")
        got = s.frame().pixel(*PATCH)
        assert colorimetric[0] < got[0] < stretched[0], got
        assert stretched[1] < got[1] < colorimetric[1], got

        reconfigure(s, "")
        assert_codes(s.frame(), colorimetric)
        s.finish()


def color_brightness():
    with session("--hdr", "on", config="output {\n brightness = 50%\n}\n") as s:
        show_patch(s, "255 255 255")
        assert_codes(s.frame(), [pq_code(203 * 0.5)] * 3)

        reconfigure(s, "output {\n reference-white = 100\n brightness = 80\n}\n")
        assert_codes(s.frame(), [pq_code(80)] * 3)
        s.finish()

    # An HDR client keeps its absolute PQ signal while SDR white dims.
    with session("--hdr", "on", config="output {\n peak = 1000\n brightness = 50\n}\n") as s:
        client = s.process([HELPER, "color-patch-copy"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"patch shown")
        s.send("Super+f")
        frame = s.frame()

        for x in range(160, 320):
            assert frame.pixel(x, 0) == (x, 769, 57), (x, frame.pixel(x, 0))

        s.finish()
