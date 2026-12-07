"""Verify Files action feedback through real pointer input and frames."""

import shutil
import subprocess
from functools import wraps
from pathlib import Path

from pointer_feedback import cursor_pixels
from visuals import config_edit, deadline


def cursor_capture(case):
    @wraps(case)
    def run(desktop):
        rule = "\napp flow-client {\n share-direct = allow\n}\n"

        with config_edit(desktop, lambda config: config + rule):
            return case(desktop)

    return run


def assert_cursor(desktop, shape):
    directory = Path(desktop.env["XCURSOR_PATH"]) / "Sunity-cursors/cursors"
    capture = desktop.home / ".files-cursor"
    binaries = Path(shutil.which("wm-bench", path=desktop.env["PATH"])).parent

    with deadline(f"capture Files {shape} cursor"):
        process = subprocess.run(
            [binaries / "examples/flow-client", "cursor-session", capture],
            input=b"f\nx\n",
            stderr=subprocess.PIPE,
            env=desktop.env,
            check=True,
        )

    lines = process.stderr.splitlines()
    _, _, width, height = next(line for line in lines if line.startswith(b"cursor ready ")).split()
    width, height = int(width), int(height)
    _, _, hot_x, hot_y = next(line for line in lines if line.startswith(b"cursor hotspot ")).split()
    hot_x, hot_y = int(hot_x), int(hot_y)
    pixels = capture.read_bytes()
    assert len(pixels) == width * height * 4
    nominal = round(int(desktop.env.get("XCURSOR_SIZE", "24")) * 1.15)

    def score(name):
        samples = cursor_pixels(directory / name, nominal)
        matches = 0

        for dx, dy, red, green, blue in samples:
            x, y = dx + hot_x, dy + hot_y

            if 0 <= x < width and 0 <= y < height:
                index = 4 * (y * width + x)
                matches += pixels[index : index + 4] == bytes((blue, green, red, 255))

        return matches / len(samples)

    expected = score(shape)
    other = score("default" if shape == "pointer" else "pointer")
    assert expected > 0.6 and expected > other + 0.1, (shape, lines, expected, other)


def hover_and_cancel(desktop, point, away, bounds=None, *, idle=None):
    x, y = point
    bounds = bounds or (x - 6, y - 6, 12, 12)
    ax, ay = away
    baseline = (idle or desktop.until_frame(lambda _: True)).crop(*bounds)

    def watch(predicate, *commands):
        return desktop.until_frame(
            lambda frame: predicate(frame.crop(*bounds)),
            trigger=lambda: desktop.pointer(*commands),
        ).crop(*bounds)

    with deadline(f"Files hover at {point}"):
        hover = watch(lambda crop: crop.max_difference(baseline) > 3, f"move {x} {y}")

    assert_cursor(desktop, "pointer")

    with deadline(f"Files press at {point}"):
        watch(lambda crop: crop.max_difference(hover) > 2, "button left down")

    with deadline(f"Files drag-off at {point}"):
        watch(lambda crop: crop.max_difference(baseline) <= 2, f"move {ax} {ay}")

    with deadline(f"Files hover before canceled release at {point}"):
        watch(lambda crop: crop.max_difference(baseline) > 3, f"move {x} {y}")

    desktop.pointer("button left up")


def check_disabled(desktop, point, *, idle=None):
    x, y = point
    bounds = (x - 6, y - 6, 12, 12)
    baseline = (idle or desktop.until_frame(lambda _: True)).crop(*bounds)
    desktop.pointer(f"move {x} {y}", "button left down")
    assert_cursor(desktop, "default")
    desktop.pointer("button left up")
    desktop.golden(bounds, baseline, tolerance=2)


def check_places_feedback(desktop, listed):
    sample = (209, 154, 12, 12)
    idle = desktop.until_frame(lambda _: True).crop(*sample)

    with deadline("Pictures link did not show pointer feedback"):
        desktop.pointer("move 170 160")
        hover = desktop.region(sample, lambda crop: crop.max_difference(idle) > 3)
        assert_cursor(desktop, "pointer")
        desktop.pointer("button left down")
        listed()
        pressed = desktop.region(sample, lambda crop: crop.max_difference(hover) > 3)
        desktop.pointer("button left up")
        desktop.region(sample, lambda crop: crop.max_difference(pressed) > 2)
