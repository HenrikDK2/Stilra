"""An X11 client's cursor shows as the pointer (`xwayland-cursor`).

Xwayland forwards X cursors as `wl_pointer.set_cursor` surfaces (or cursor-shape requests).
The X client's red child sets the `hand2` glyph cursor, its white parent keeps the default
arrow; the captured pointer must switch between the two, never stay the arrow.
"""

import os
import sys
import time
from pathlib import Path

from frame_pixels import Frame
from pointer_feedback import allow_cursor_capture, assert_cursor
from visuals import config_edit, deadline

RED = (255, 0, 0)
WHITE = (255, 255, 255)


def bounds_of(frame, color):
    """Bounding box of the pixels equal to `color`, scanned on a 2px grid."""
    hits = [
        (x, y)
        for y in range(0, frame.height, 2)
        for x in range(0, frame.width, 2)
        if frame.pixel(x, y) == color
    ]

    if not hits:
        return None

    xs, ys = [x for x, _ in hits], [y for _, y in hits]

    return min(xs), min(ys), max(xs), max(ys)


REACH = 28


def ink(desktop, point, base):
    """(width, height, pixels) of the pointer sprite over a uniform `base` background."""
    frame = Frame.parse(desktop.run("grim", "-c", "-t", "ppm", "-"))
    x0, y0 = point
    hits = [
        (x, y)
        for y in range(y0 - REACH, y0 + REACH)
        for x in range(x0 - REACH, x0 + REACH)
        if frame.pixel(x, y) != base
    ]

    if not hits:
        return 0, 0, 0

    xs, ys = [x for x, _ in hits], [y for _, y in hits]

    return max(xs) - min(xs) + 1, max(ys) - min(ys) + 1, len(hits)


def alike(one, other):
    return all(abs(a - b) <= max(2, 0.1 * max(a, b)) for a, b in zip(one, other))


def settled(desktop, point, base, want):
    """Xwayland answers a pointer move with its cursor asynchronously: retry the capture.

    `want(sprite)` judges the sprite footprint; the last footprint explains a failure."""
    limit = time.monotonic() + 8

    while True:
        sprite = ink(desktop, point, base)

        if want(sprite):
            return sprite

        assert time.monotonic() < limit, f"pointer at {point} never matched: {sprite}"
        time.sleep(0.2)


def xwayland_cursor(desktop):
    desktop.step("an X11 window's hand2 cursor shows over its child and the arrow elsewhere")
    script = Path(__file__).with_name("x11_cursor.py")
    fifo = desktop.home / "x11-cursor.fifo"
    os.mkfifo(fifo)
    rules = f"""
app journey-x11-cursor {{
 workspace = 2
 start = {sys.executable} {script} journey-x11-cursor {fifo}
}}
"""

    def edit(config):
        return allow_cursor_capture(config + rules)

    with config_edit(desktop, edit):
        red = None

        def mapped(frame):
            nonlocal red
            red = bounds_of(frame, RED)

            return red is not None

        with deadline("the X11 cursor window did not map on workspace 2"):
            desktop.until_frame(mapped, trigger=lambda: desktop.key("Super+2"))

        left, top, right, bottom = red
        inside = ((left + right) // 2, (top + bottom) // 2)
        outside = (right + (right - left) // 2, inside[1])

        with deadline("the X11 window's white part is not beside the red child"):
            frame = desktop.until_frame(lambda _: True)
            assert frame.pixel(*outside) == WHITE, (inside, outside, frame.pixel(*outside))

        desktop.pointer("move %d %d" % outside)
        arrow = settled(desktop, outside, WHITE, lambda sprite: sprite[2] > 40)

        # The hand2 glyph is a different picture from the arrow, never the arrow left over.
        desktop.pointer("move %d %d" % inside)
        hand = settled(
            desktop, inside, RED, lambda sprite: sprite[2] > 40 and not alike(sprite, arrow)
        )
        assert hand[2] != arrow[2], (arrow, hand)

        desktop.pointer("move %d %d" % outside)
        settled(desktop, outside, WHITE, lambda sprite: alike(sprite, arrow))

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")

    bare_window_cursor(desktop)


GREEN = (0, 255, 0)


def theme_arrow(desktop, point):
    """The pointer at `point` is the theme's default arrow, pixel for pixel."""
    limit = time.monotonic() + 8

    while True:
        try:
            return assert_cursor(desktop, *point, "default", "left_ptr")
        except AssertionError:
            if time.monotonic() > limit:
                raise

            time.sleep(0.2)


def bare_window_cursor(desktop):
    """A window that sets no cursor shows the themed arrow, not the X server's "X"."""
    desktop.step("an X11 window with no cursor of its own shows the themed arrow")
    script = Path(__file__).with_name("x11_cursor.py")
    fifo = desktop.home / "x11-bare.fifo"
    os.mkfifo(fifo)
    rules = f"""
app journey-x11-bare {{
 workspace = 3
 start = {sys.executable} {script} journey-x11-bare {fifo} bare
}}
"""

    def edit(config):
        return allow_cursor_capture(config + rules)

    with config_edit(desktop, edit):
        green = None

        def mapped(frame):
            nonlocal green
            green = bounds_of(frame, GREEN)

            return green is not None

        with deadline("the bare X11 window did not map on workspace 3"):
            desktop.until_frame(mapped, trigger=lambda: desktop.key("Super+3"))

        left, top, right, bottom = green
        inside = ((left + right) // 2, (top + bottom) // 2)
        desktop.pointer("move %d %d" % inside)
        theme_arrow(desktop, inside)

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")
