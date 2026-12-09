"""Verify rendered wallpaper, blur and configuration changes."""

import os
import re
import signal
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from focus_geometry import (
    DIVIDER as DIVIDER,
    OUTLINE as OUTLINE,
    assert_outline as assert_outline,
    has_outline as has_outline,
    window_outline as window_outline,
    missing_sides as missing_sides,
    focused_bounds as focused_bounds,
    outline_bounds as outline_bounds,
)
from frame_pixels import Frame
from session_io import log_lines
import vclock


BLUE = (34, 96, 142)
RED = (190, 48, 36)
# Two parallel software-rendered desktops saturate a 4 CPU host (cloud containers): with the
# default 1x deadlines a full run failed 6 unrelated cases, at 2x only 1. Larger hosts keep 1x.
TIMEOUT_SCALE = int(
    os.environ.get("JOURNEY_TIMEOUT_SCALE", "2" if len(os.sched_getaffinity(0)) <= 4 else "1")
)
TEST_TIME_SCALE = int(os.environ.get("WM_TEST_TIME_SCALE", "1"))
FIELD_FOCUS = bytes((247, 181, 74))


def field_caret(frame, focus=FIELD_FOCUS, *, selection=None):
    """Find a focus-colored caret inside a focus-colored horizontal border."""
    border = focus * 32

    data, stride = frame.data, frame.stride

    for y in range(frame.height - 14):
        # Search the bytearray in place; copying every row dominated the scan.
        at = data.find(border, y * stride, (y + 1) * stride)
        x = at - y * stride if at >= 0 else -1

        if x < 0 or x % 3:
            continue

        left = x // 3
        right = left + 32
        row = frame.row(y)

        while row[right * 3 : right * 3 + 3] == focus:
            right += 1

        # A rounded top edge can start to the right of the first insertion point.
        middle = frame.row(y + 12)
        edge = middle.find(focus, max(0, left - 12) * 3, (left + 1) * 3)
        inside = edge // 3 + 3 if edge >= 0 and edge % 3 == 0 else left + 3
        end = min(y + 30, frame.height)

        rows = [frame.row(scan) for scan in range(y + 4, end)]

        if selection and not any(selection * 24 in row[inside * 3 : right * 3] for row in rows):
            continue

        for column in range(inside, right - 3):
            streak = 0

            for scan_row in rows:
                pixel = scan_row[column * 3 : column * 3 + 3]
                streak = streak + 1 if pixel == focus else 0

                if streak >= 6:
                    return column

    return None


@contextmanager
def deadline(message, seconds=4):
    remaining = signal.alarm(0)
    limit = seconds * TIMEOUT_SCALE
    signal.alarm(min(limit, remaining) if remaining else limit)
    started = vclock.REAL_S()

    # On the virtual clock the same limit also expires in virtual time, which skips ahead.
    try:
        with vclock.window(limit):
            yield
    except TimeoutError as error:
        raise AssertionError(message) from error
    finally:
        signal.alarm(max(1, remaining - int(vclock.REAL_S() - started)) if remaining else 0)


def wm_event(desktop, pattern, after, *, log=None):
    with ExitStack() as stack:
        for row in log_lines(log or desktop.log, stack):
            timestamp = re.search(rb"\bmono_ns=(\d+)", row)

            if timestamp and int(timestamp[1]) >= after and re.search(pattern, row):
                return row


def first_map(desktop, label, after):
    return wm_event(desktop, label + rb".*msg=first map", after)


@contextmanager
def config_edit(desktop, change):
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    original = config.read_text()

    def save(text):
        edited = config.with_suffix(".journey")
        edited.write_text(text)
        started = time.monotonic_ns()
        os.replace(edited, config)

        with deadline("wm did not apply the config edit"):
            wm_event(desktop, rb'result="ok" .*msg=configuration reload finished', started)

    try:
        save(change(original))
        yield
    finally:
        save(original)


def replace_wallpaper(config, settings):
    return re.sub(r"(?m)^wallpaper \{[^}]*\}", "wallpaper {\n" + settings + "\n}", config)


def ppm(path, width, height, colors):
    path.write_bytes(
        f"P6\n{width} {height}\n255\n".encode() + b"".join(bytes(color) for color in colors)
    )


@contextmanager
def frost_backdrop(desktop, *, horizontal=False):
    frame = desktop.until_frame(lambda _: True)

    with TemporaryDirectory(dir=desktop.home) as directory:
        image = Path(directory) / "stripes.ppm"

        if horizontal:
            rows = [bytes((level,)) * (frame.width * 3) for level in (16, 240)]
            pixels = b"".join(rows[y // 5 % 2] for y in range(frame.height))
        else:
            row = bytes(
                16 if x // 5 % 2 == 0 else 240 for x in range(frame.width) for _ in range(3)
            )
            pixels = row * frame.height

        image.write_bytes(f"P6\n{frame.width} {frame.height}\n255\n".encode() + pixels)
        settings = f"path = {image}\nmode = fill"

        with config_edit(desktop, lambda config: replace_wallpaper(config, settings)):

            def stripes_visible(shot):
                levels = [
                    shot.pixel(500, index)[0] if horizontal else shot.pixel(index, 100)[0]
                    for index in range(500, 530)
                ]
                return min(levels) <= 20 and max(levels) >= 235

            yield desktop.until_frame(stripes_visible)


def assert_frost(frame, backdrop, area, *, limit=16):
    x, y, width, height = area

    def differences(image, row):
        levels = [image.pixel(col, row)[0] for col in range(x, x + width)]
        return [right - left for left, right in zip(levels, levels[1:])]

    rows = []

    for row in range(y, y + height):
        reference = differences(backdrop, row)
        raw = sum(value * value for value in reference)
        assert raw / (width - 1) > 2500, area
        # Measure the high-frequency component in phase with the original stripe edges.
        # This leaves out unrelated text and the slow gradients left by the blur.
        aligned = sum(a * b for a, b in zip(differences(frame, row), reference, strict=True))
        rows.append(aligned * aligned / (raw * (width - 1)))

    result = sorted(rows)[len(rows) // 2]
    assert result < limit, f"sharp backdrop at {area}: squared high-frequency energy {result:.2f}"


def opaque_menu(frame, backdrop, y):
    padding = (88, y - 8, 24, 16)
    foreground = frame.crop(*padding).data
    background = backdrop.crop(*padding).data
    fill = bytes((20, 22, 28))
    covered = [
        background[index]
        for index in range(0, len(foreground), 3)
        if foreground[index : index + 3] == fill
    ]

    return len(covered) >= 24 and min(covered) < 25 and max(covered) > 230


def assert_opaque_menu(frame, backdrop, y):
    assert opaque_menu(frame, backdrop, y), (88, y - 8, 24, 16)


def desktop_color(desktop, color, *, trigger=None):
    return desktop.until_frame(
        lambda frame: all(
            frame.pixel(x, y) == color
            for x, y in ((120, 120), (frame.width - 30, 30), (frame.width - 30, frame.height - 30))
        ),
        trigger=trigger,
    )


def wallpaper(desktop):
    if "STILRA_HEADLESS_OUTPUTS" in desktop.env:
        desktop.step("plug and unplug the mixed-scale wallpaper output")

        def enable_secondary(config):
            return config.replace("output WM-2 {\n enabled = no", "output WM-2 {")

        with config_edit(desktop, enable_secondary):
            with deadline("secondary output did not draw wallpaper in its configured mode"):
                desktop.until_frame(
                    lambda frame: (
                        frame.width == 2880
                        and all(
                            frame.pixel(x, y) == BLUE
                            for x, y in ((120, 80), (2500, 80), (2800, 950))
                        )
                    )
                )

        with deadline("primary wallpaper did not survive unplug"):
            desktop.until_frame(
                lambda frame: (
                    frame.width == 1920
                    and all(frame.pixel(x, y) == BLUE for x, y in ((120, 80), (1800, 950)))
                )
            )

    desktop.step("transition between folder slideshow images with both slide and cut")

    with TemporaryDirectory(dir=desktop.home) as directory:
        folder = Path(directory)
        first = folder / "01.ppm"
        ppm(first, 1, 4, [BLUE, RED, RED, BLUE])
        ppm(folder / "02.ppm", 1, 4, [RED, BLUE, BLUE, RED])
        settings = (
            f"path = {folder}\nmode = fill\ninterval = {700 * TEST_TIME_SCALE}ms\n"
            "order = sorted\ntransition = slide\nduration = 300ms"
        )

        with config_edit(desktop, lambda config: replace_wallpaper(config, settings)):
            with deadline(
                "wallpaper did not center-crop the red slideshow image", 4 * TEST_TIME_SCALE
            ):
                desktop_color(desktop, RED)

            with deadline(
                "wallpaper did not slide from the original red image", 4 * TEST_TIME_SCALE
            ):
                desktop.until_frame(
                    lambda frame: (
                        frame.pixel(120, frame.height // 2) == RED
                        and frame.pixel(frame.width - 30, frame.height // 2) == BLUE
                    ),
                    trigger=lambda: ppm(first, 1, 1, [(0, 255, 0)]),
                )

            with deadline(
                "wallpaper did not advance to the blue slideshow image", 4 * TEST_TIME_SCALE
            ):
                desktop_color(desktop, BLUE)

        ppm(first, 1, 1, [RED])
        cut = settings.replace("duration = 300ms", "duration = 0ms")

        with config_edit(desktop, lambda config: replace_wallpaper(config, cut)):
            with deadline("wallpaper did not cut from red to blue", 4 * TEST_TIME_SCALE):
                desktop_color(desktop, RED)
                desktop_color(desktop, BLUE)

            restoring = time.monotonic_ns()

    with deadline("restored wallpaper did not map"):
        first_map(desktop, rb'namespace="wallpaper"', restoring)

    desktop_color(desktop, BLUE)


def reload_config(desktop):
    desktop.step("edit wallpaper color in the running session and restore it")

    with config_edit(
        desktop, lambda config: replace_wallpaper(config, "mode = solid\ncolor = #be3024")
    ):
        with deadline("saved config did not change the desktop"):
            desktop_color(desktop, RED)

    desktop_color(desktop, BLUE)


@contextmanager
def blur_backdrop(desktop):
    with TemporaryDirectory(dir=desktop.home) as directory:
        image = Path(directory) / "edge.ppm"
        image.write_bytes(b"P6\n1920 1080\n255\n" + (bytes(RED) * 960 + bytes(BLUE) * 960) * 1080)
        settings = f"path = {image}\nmode = fill"

        with config_edit(desktop, lambda config: replace_wallpaper(config, settings)):
            with deadline("sharp wallpaper edge did not render"):
                desktop.until_frame(
                    lambda frame: (
                        frame.pixel(120, 120) == RED and frame.pixel(frame.width - 30, 120) == BLUE
                    )
                )

            yield

    desktop_color(desktop, BLUE)


def edge_is_blurred(frame, y, minimum_contrast):
    center = frame.width // 2
    left = frame.pixel(center - 40, y)
    right = frame.pixel(center + 40, y)
    near_left = frame.pixel(center - 4, y)
    near_right = frame.pixel(center + 4, y)
    contrast = left[0] - right[0]

    return (
        contrast > minimum_contrast
        and left[0] - near_left[0] >= 5
        and near_right[0] - right[0] >= 5
    )


SUNITY_FILL = (29, 36, 63)


def focus_outline(config):
    if re.search(r"(?m)^\s*outline-active\s*=", config):
        return re.sub(r"(?m)^(\s*outline-active\s*=).*$", r"\1 #fd13b7", config)

    if re.search(r"(?m)^theme\s*\{", config):
        return re.sub(r"(?m)^theme\s*\{", "theme {\n outline-active = #fd13b7", config)

    return config + "\ntheme {\n outline-active = #fd13b7\n}\n"


def outline(desktop, message, predicate=lambda bounds: True, *, trigger=None, frame_ready=None):
    bounds = None

    def matches(frame):
        nonlocal bounds

        if frame_ready is not None and not frame_ready(frame):
            return False

        bounds = focused_bounds(frame)

        return bounds is not None and predicate(bounds)

    try:
        with deadline(message):
            desktop.until_frame(matches, trigger=trigger)
    except AssertionError as error:
        raise AssertionError(f"{message}; last focused bounds: {bounds}") from error

    return bounds


def visible_cursor(desktop):
    desktop.step("inspect the dark Sunity pointer in a real output capture")
    activation = (desktop.home / "activation").read_text().splitlines()[0]
    assert {"XCURSOR_THEME", "XCURSOR_PATH", "XCURSOR_SIZE"} <= set(activation.split())
    assert (Path(desktop.env["XCURSOR_PATH"]) / "Sunity-cursors/cursors/left_ptr").is_file()
    width, height = map(int, desktop.env["WM_BENCH_SIZE"].split("x"))
    x, y = round(400 * width / 1920), round(400 * height / 1080)

    def capture():
        with deadline("grim did not capture the output with its cursor"):
            frame = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))

        return frame.crop(x - 4, y - 4, 36, 36)

    desktop.pointer("move 620 440")
    baseline = capture()

    try:
        desktop.pointer(f"move {x} {y}")
        visible = capture()
        assert visible.max_difference(baseline) > 40, "captured pointer did not become visible"
        assert any(
            visible.pixel(x, y) == SUNITY_FILL
            for y in range(visible.height)
            for x in range(visible.width)
        ), "captured pointer did not use the dark Sunity fill"
    finally:
        desktop.pointer("move 960 540")
