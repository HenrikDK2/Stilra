"""Check rendered tiling gaps and snap zones with real windows."""

import re
import time
from contextlib import ExitStack

from apps import application
from drag_cadence import held_drag
from visuals import BLUE, config_edit, deadline, first_map, focused_bounds, outline, outline_bounds


FOOT = ["foot", "-w", "640x360"]
FOOT_MAP = rb'app_id=Some\("foot"\)'


def normal_default(desktop, baseline):
    desktop.step("split the 1920×1080 usable area when a second window opens")
    left, top, right, bottom = baseline
    assert baseline == (83, 0, 1919, 1079), baseline
    middle = left + (right - left + 1) // 2
    left_tile = (left, top, middle - 1, bottom)
    right_tile = (middle, top, right, bottom)

    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        outline(desktop, "second window did not take the left half", lambda box: box == left_tile)
        desktop.key("Super+Right")
        outline(desktop, "first window did not take the right half", lambda box: box == right_tile)


def wide_default(desktop, stack):
    desktop.step("measure the usable area with an explicit one-column layout")

    with (
        config_edit(desktop, lambda config: config + "\nlayout journey {\n columns = 1\n}\n"),
        ExitStack() as explicit_stack,
    ):
        client(explicit_stack, desktop, FOOT, FOOT_MAP)
        left, top, right, bottom = outline(
            desktop, "explicit layout did not fill the wide output", lambda box: box[2] == 5119
        )

    desktop.step("keep the wide master centered and open windows in the right and left columns")
    gap = 13  # 11 logical pixels at scale 1.15.
    available = right - left + 1 - 4 * gap
    middle = left + 2 * gap + available // 4
    right_column = left + 3 * gap + 3 * available // 4
    master = (middle, top + gap, right_column - gap - 1, bottom - gap)
    sides = (
        (right_column, top + gap, right - gap, bottom - gap),
        (left + gap, top + gap, middle - gap - 1, bottom - gap),
    )

    with config_edit(desktop, lambda config: config + "\ngaps {\n inner = 11\n outer = 11\n}\n"):
        client(stack, desktop, FOOT, FOOT_MAP)
        outline(desktop, "wide master did not reserve empty columns", lambda box: box == master)

        with ExitStack() as sides_stack:
            for expected in sides:
                client(sides_stack, desktop, FOOT, FOOT_MAP)
                outline(
                    desktop,
                    "new window did not take the next side column",
                    lambda box: box == expected,
                )

            desktop.key("Super+Right")
            outline(desktop, "wide master moved after opening sides", lambda box: box == master)


def client(stack, desktop, argv, label):
    started = time.monotonic_ns()
    process = stack.enter_context(application(desktop, argv))

    with deadline(f"{argv[0]} never mapped"):
        first_map(desktop, label, started)

    return process


def workspace_switch_geometry(desktop, tiled):
    desktop.step("switch away from tiled and floating foot windows and back with animations on")
    inactive = bytes((35, 185, 97))

    def settings(config):
        config = re.sub(r"(?m)^[ \t]*outline-inactive[ \t]*=.*\n", "", config)
        config = re.sub(r"(?m)^theme\s*\{", "theme {\n outline-inactive = #23b961", config)
        config = config.replace(
            "animations {\n enabled = no",
            "animations {\n enabled = yes\n focus = off\n workspace = linear 480ms",
        )

        return config

    def bounds(frame):
        return outline_bounds(frame, inactive), focused_bounds(frame)

    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        second_tile = outline(desktop, "second foot did not tile", lambda box: box != tiled)
        floating = outline(
            desktop,
            "second foot did not float",
            lambda box: box[2] - box[0] < second_tile[2] - second_tile[0],
            trigger=lambda: desktop.key("Super+t"),
        )
        stack.enter_context(config_edit(desktop, settings))
        shown = tiled, floating
        hidden = None, None

        with deadline("tiled and floating outlines did not settle"):
            desktop.until_frame(lambda frame: bounds(frame) == shown)

        for key, before, after in (("Super+2", shown, hidden), ("Super+1", hidden, shown)):

            def switched(frame):
                actual = bounds(frame)
                assert actual in (before, after), f"{key} moved workspace windows: {actual}"

                return actual == after

            with deadline(f"{key} did not switch workspace"):
                desktop.until_frame(switched, trigger=lambda: desktop.key(key))


def tile_zones(desktop, baseline):
    desktop.key("Super+2")

    try:
        with ExitStack() as stack:
            client(stack, desktop, ["foot", "-w", "640x360"], rb'app_id=Some\("foot"\)')
            check_zones(desktop, baseline)
    finally:
        desktop.key("Super+1")


def check_zones(desktop, baseline):
    desktop.step("show all three zones during a Shift drag and drop into the empty right zone")
    gap = 13  # 11 logical pixels at scale 1.15.
    left, top, right, bottom = baseline
    available = right - left + 1 - 4 * gap
    starts = (left + gap, left + 2 * gap + available // 4, left + 3 * gap + 3 * available // 4)
    target = (starts[2], top + gap, right - gap, bottom - gap)
    center = ((left + right) // 2, (top + bottom) // 2)

    with config_edit(
        desktop,
        lambda config: (
            config
            + """
layout journey {
 columns = 25% 50% 25%
 fill = middle, left, right
 extra = right
}
gaps {
 inner = 11
 outer = 11
}
"""
        ),
    ):
        outline(desktop, "reload did not apply outer gaps", lambda box: box[0] == starts[0])

        with held_drag(desktop, "left", center) as send:
            send("key 42 down")
            send("key 42 up")
            send(f"move {(starts[2] + right) // 2} {(top + 3 * bottom) // 4}")

            def preview(frame):
                y = top + gap + 32

                return all(
                    frame.pixel(x, y) != BLUE and frame.pixel(x - 1, y) == BLUE for x in starts
                )

            with deadline("Shift drag did not show all three zone outlines"):
                desktop.until_frame(preview)

        outline(desktop, "drop did not reserve the 25% right zone", lambda box: box == target)


def tile_gaps(desktop, baseline):
    desktop.step("reload equal gaps and measure tile edges beside the panel and other windows")

    with ExitStack() as stack:
        for _ in range(2):
            client(stack, desktop, ["foot", "-w", "640x360"], rb'app_id=Some\("foot"\)')

        left, top, right, bottom = baseline
        gap = 13
        split_x = left + gap + (right - left + 1 - 3 * gap) // 2
        split_y = top + gap + (bottom - top + 1 - 3 * gap) // 2
        master = (left + gap, top + gap, split_x - 1, bottom - gap)
        upper = (split_x + gap, top + gap, right - gap, split_y - 1)
        lower = (split_x + gap, split_y + gap, right - gap, bottom - gap)

        gaps = "\ngaps {\n inner = 11\n outer = 11\n}\n"

        with config_edit(desktop, lambda config: config + gaps):
            outline(desktop, "wrong gap beside master or panel", lambda box: box == master)
            desktop.key("Super+Right")
            first = outline(desktop, "wrong stack outline", lambda box: box in (upper, lower))
            desktop.key("Super+Down" if first == upper else "Super+Up")
            other = lower if first == upper else upper
            outline(desktop, "wrong stack or output gap", lambda box: box == other)
