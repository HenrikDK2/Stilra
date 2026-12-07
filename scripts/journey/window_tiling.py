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

    desktop.key("Super+2")

    try:
        with ExitStack() as stack:
            client(stack, desktop, FOOT, FOOT_MAP)
            center_drop(desktop, baseline, ((left - 1, top + 32),))
    finally:
        desktop.key("Super+1")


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
        center_drop(desktop, master, ((master[0] - 1, top + gap + 32),))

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
            desktop.key("Super+Right")
            outline(desktop, "right tile did not take focus", lambda box: box == sides[0])

            left, top, right, bottom = master
            lower = top + (bottom - top + 1 - gap) // 2 + gap
            center_drop(
                desktop,
                (left, lower, right, bottom),
                ((left + 32, top + 32), (left - 1, lower + 32), (right + 1, lower + 32)),
                start=((sides[0][0] + sides[0][2]) // 2, (top + bottom) // 2),
            )


def center_drop(desktop, target, outside, *, start=None):
    desktop.step("highlight the center drop slot and tile foot into that exact rectangle")
    left, top, right, bottom = target
    center = ((left + right) // 2, (top + bottom) // 2)

    with held_drag(desktop, "left", start or center) as send:
        if start:
            send(f"move {center[0]} {center[1]}")

        outline(
            desktop,
            "foot did not float over the drop slot",
            lambda box: box[2] - box[0] < 900 and box[0] < center[0] < box[2],
        )
        before = desktop.until_frame(lambda frame: True)

        with deadline("center preview did not match the final tile"):
            desktop.until_frame(
                lambda frame: preview_matches(frame, target, outside, before),
                trigger=lambda: send("key 42 down"),
            )

        send("key 42 up")

    outline(desktop, "center drop did not match the highlighted tile", lambda box: box == target)


def preview_matches(frame, target, outside, before=None):
    left, top, right, bottom = target
    inside = ((left, top + 32), (right, top + 32), (left + 32, bottom))

    def original(x, y):
        return before.pixel(x, y) if before else BLUE

    return all(frame.pixel(x, y) == (160, 176, 208) for x, y in inside) and all(
        frame.pixel(x, y) == original(x, y) for x, y in outside
    )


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


def carry_workspace_move(desktop):
    with ExitStack() as stack:
        desktop.key("Super+5")
        stack.callback(desktop.key, "Super+1")
        gtk = [
            "env",
            "GDK_BACKEND=wayland",
            "GSK_RENDERER=cairo",
            "GTK_A11Y=none",
            "journey-minimize",
        ]
        client(stack, desktop, gtk, rb"(?i:minimize)")

        for modifier, source, target in ((False, 5, 6), (True, 6, 7)):
            path = "Super+left" if modifier else "GTK title bar"
            desktop.step(f"carry a {path} move across workspaces and release")
            bounds = outline(desktop, "GTK window did not appear before its move")
            x = (bounds[0] + bounds[2]) // 2
            y = (bounds[1] + bounds[3]) // 2 if modifier else bounds[1] + 24

            with held_drag(desktop, "left", (x, y), modifier=modifier) as send:
                send(f"move {x + 42} {y + 28}")
                before = outline(
                    desktop,
                    f"{path} did not move GTK",
                    lambda box: box != bounds and box[2] - box[0] < 1300,
                )
                desktop.key(f"Super+{target}")
                send(f"move {x + 66} {y + 42}")
                moved = (before[0] + 24, before[1] + 14, before[2] + 24, before[3] + 14)
                outline(
                    desktop,
                    f"{path} lost its offset or grab during switch",
                    lambda box: box == moved,
                )

            desktop.pointer(f"move {x + 97} {y + 66}")

            with deadline(f"{path} left a copy on the source workspace"):
                desktop.until_frame(
                    lambda frame: focused_bounds(frame) is None,
                    trigger=lambda: desktop.key(f"Super+{source}"),
                )

            outline(
                desktop,
                f"{path} kept moving after button release",
                lambda box: box == moved,
                trigger=lambda: desktop.key(f"Super+{target}"),
            )


def tile_zones(desktop, baseline):
    desktop.key("Super+2")

    try:
        with ExitStack() as stack:
            client(stack, desktop, ["foot", "-w", "640x360"], rb'app_id=Some\("foot"\)')
            check_zones(desktop, baseline)
    finally:
        desktop.key("Super+1")


def check_zones(desktop, baseline):
    desktop.step("highlight only the empty right zone and drop into it")
    gap = 13  # 11 logical pixels at scale 1.15.
    left, top, right, bottom = baseline
    available = right - left + 1 - 4 * gap
    starts = (left + gap, left + 2 * gap + available // 4, left + 3 * gap + 3 * available // 4)
    target = (starts[2], top + gap, right - gap, bottom - gap)
    outside = tuple((x, top + gap + 32) for x in (*starts[:2], starts[2] - 1))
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

            with deadline("Shift drag did not highlight only the empty right zone"):
                desktop.until_frame(lambda frame: preview_matches(frame, target, outside))

        outline(desktop, "drop did not reserve the 25% right zone", lambda box: box == target)
        next_tile = (starts[0], top + gap, starts[1] - gap - 1, bottom - gap)
        repeat_zone_drop(desktop, target, next_tile)
        move_after_drop(desktop, next_tile, (right - left + 1) // 20)


def repeat_zone_drop(desktop, origin, target):
    desktop.step("grab the placed tile, follow the pointer, and drop into the left zone")
    left, top, _, _ = origin
    x, y = left + 80, top + 100

    with held_drag(desktop, "left", (x, y)) as send:
        send("key 42 down")
        send("key 42 up")
        outline(
            desktop,
            "second Shift-drag jumped away from the tile",
            lambda box: box[:2] == (left, top),
        )
        send(f"move {x - 48} {y + 8}")
        outline(
            desktop,
            "second Shift-drag did not move from the tile by the pointer delta",
            lambda box: box[:2] == (left - 48, top + 8),
        )
        send(f"move {target[2] - 32} {y + 8}")

        with deadline("second Shift-drag did not highlight the left zone"):
            desktop.until_frame(
                lambda frame: frame.pixel(target[0], target[1] + 32) == (160, 176, 208)
            )

    outline(desktop, "second drop did not tile into the left zone", lambda box: box == target)


def move_after_drop(desktop, tile, nudge):
    desktop.step("move the dropped window with a plain drag and the keyboard")
    left, top, _, _ = tile

    with held_drag(desktop, "left", (left + 80, top + 100)) as send:
        send(f"move {left + 144} {top + 100}")
        outline(
            desktop,
            "plain drag did not move the dropped tile",
            lambda box: box[:2] == (left + 64, top),
        )

    outline(
        desktop,
        "keyboard did not nudge the floating window after the plain drag",
        lambda box: box[:2] == (left + 64 + nudge, top),
        trigger=lambda: desktop.key("Super+Shift+Right"),
    )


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
