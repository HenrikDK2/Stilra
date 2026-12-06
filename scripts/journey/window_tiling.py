"""Check rendered tiling gaps and snap zones with real windows."""

import time
from contextlib import ExitStack

from apps import application
from drag_cadence import held_drag
from visuals import BLUE, config_edit, deadline, first_map, outline


def client(stack, desktop, argv, label):
    started = time.monotonic_ns()
    process = stack.enter_context(application(desktop, argv))

    with deadline(f"{argv[0]} never mapped"):
        first_map(desktop, label, started)

    return process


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
