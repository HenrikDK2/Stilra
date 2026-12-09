"""The pointer on an HDR output is the SDR sprite through the SDR transform (`hdr-cursor`).

The compositor draws the theme or client cursor in the output pass, never on a plane
(a plane sprite would scan out as raw PQ codes) and never as a CPU frame: every opaque
sprite pixel must carry the PQ code SDR content of the same color gets.
"""

import re
from pathlib import Path

from hdr_sdr_match import TOLERANCE, edid, expected, solid
from pointer_feedback import cursor_pixels, cursor_theme
from seek import open_seek
from visuals import config_edit, deadline

REACH = 2  # fractional output scales may shift the sprite by a pixel or two
HIT_RATIO = 0.9


def hits(frame, samples, left, top, native=True):
    """Fraction of opaque sprite pixels showing the PQ code of their SDR color."""
    count = 0

    for dx, dy, red, green, blue in samples:
        x, y = left + dx, top + dy

        if 0 <= x < frame.width and 0 <= y < frame.height:
            want = expected((red, green, blue), native)
            count += all(abs(g - w) <= TOLERANCE for g, w in zip(frame.pixel(x, y), want))

    return count / len(samples)


def best(frame, samples, x, y):
    return max(
        hits(frame, samples, x + dx, y + dy)
        for dx in range(-REACH, REACH + 1)
        for dy in range(-REACH, REACH + 1)
    )


def assert_sprite(desktop, x, y, shape, others):
    """The frame shows `shape` as PQ-coded SDR pixels at (x, y), and not the others."""
    root, nominal = cursor_theme(desktop)
    path = next(root / name for name in shape if (root / name).is_file())
    samples = cursor_pixels(path, nominal)
    rivals = [cursor_pixels(root / name, nominal) for name in others if (root / name).is_file()]
    seen = []

    def settled(frame):
        score = best(frame, samples, x, y)
        seen.append(score)

        return score >= HIT_RATIO and all(
            score > best(frame, rival, x, y) + 0.1 for rival in rivals
        )

    try:
        with deadline(f"HDR pointer {path.name} never matched its SDR transform"):
            return desktop.until_frame(settled)
    except AssertionError as error:
        raise AssertionError(f"{path.name}: best hit ratios {seen[-3:]}") from error


def scaled(desktop, x, y):
    width, height = map(int, desktop.env["WM_BENCH_SIZE"].split("x"))

    return round(x * width / 1920), round(y * height / 1080)


def hdr_cursor(desktop):
    desktop.step("HDR output draws the theme and client pointers as the SDR transform")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    (config / "fixture.edid").write_bytes(edid())
    flag = Path(desktop.env["WM_TEST_FRAMES_CURSOR"])
    flag.touch()

    def hdr_on(text):
        tuned = re.sub(r"(?m)^output \{", "output {\n sdr-gamut = native", text, count=1)

        return tuned + "\noutput WM-1 {\n hdr = yes\n}\n"

    try:
        with config_edit(desktop, hdr_on), config_edit(desktop, solid((90, 90, 90))):
            x, y = scaled(desktop, 400, 400)
            desktop.pointer(f"move {x} {y}")
            assert_sprite(desktop, x, y, ("default", "left_ptr"), ("text", "pointer", "grabbing"))

            # A pointer-only move recomposes the old and new sprite rectangles.
            x, y = scaled(desktop, 700, 300)
            desktop.pointer(f"move {x} {y}")
            frame = assert_sprite(
                desktop, x, y, ("default", "left_ptr"), ("text", "pointer", "grabbing")
            )
            old = scaled(desktop, 400, 400)
            assert frame.pixel(*old) == frame.pixel(old[0] + 40, old[1] + 40), (
                "the old pointer position kept its sprite"
            )

            # A client cursor-shape request (Seek's text field) shows the I-beam.
            open_seek(desktop, "Super+space")
            x, y = scaled(desktop, 960, 340)
            desktop.pointer(f"move {x} {y}")
            assert_sprite(desktop, x, y, ("text", "xterm"), ("default", "pointer", "grabbing"))
            desktop.key("Escape")

            status = desktop.run("stilra", "hdr", "status", "--verbose").decode()
            assert "cursor path=gpu-pass" in status or "cursor path=cpu" in status, status
    finally:
        flag.unlink(missing_ok=True)
        (config / "fixture.edid").unlink(missing_ok=True)
