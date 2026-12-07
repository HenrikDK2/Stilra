"""Check numbered app tiles with real Wayland terminals."""

import os
import sys
import time
from contextlib import ExitStack
from pathlib import Path

from visuals import BLUE, config_edit, deadline, focused_bounds, outline, wm_event
from window_tiling import FOOT, FOOT_MAP, client


WHITE = (255, 255, 255)


def tile_reservations(desktop):
    desktop.step("keep silent app tiles in order while a reserved app is absent")
    rules = """
layout reserved {
 columns = 1 1 1
}
app journey-slot-1 {
 workspace = 2
 silent = yes
 tile-slot = 1
}
app journey-slot-2 {
 workspace = 2
 silent = yes
 tile-slot = 2
}
app journey-slot-3 {
 workspace = 2
 silent = yes
 tile-slot = 3
}
"""
    colors = ("ad352b", "295caa", "258046")

    def launch(stack, slot):
        app = f"journey-slot-{slot}"
        client(
            stack,
            desktop,
            [*FOOT, "-a", app, "-o", f"colors-dark.background={colors[slot - 1]}"],
            app.encode(),
        )

    with config_edit(desktop, lambda config: config + rules), ExitStack() as stack:
        # A regular window on workspace 1 makes a focus steal visible.
        client(stack, desktop, FOOT, FOOT_MAP)
        anchor = outline(desktop, "reservation focus anchor did not map")
        palette = [BLUE, *(tuple(bytes.fromhex(color)) for color in colors)]

        def tiles(frame, slots):
            left, top, right, bottom = anchor
            width = right - left + 1
            y = (top + bottom) // 2

            return all(
                frame.pixel(left + width * (2 * i + 1) // 6, y) == palette[slot]
                for i, slot in enumerate(slots)
            )

        def show(slots):
            with deadline(f"the workspace did not show numbered tiles {slots}"):
                desktop.until_frame(
                    lambda frame: tiles(frame, slots), trigger=lambda: desktop.key("Super+2")
                )

        try:
            with ExitStack() as last:
                launch(last, 3)
                outline(
                    desktop,
                    "the workspace 1 terminal did not respond after the silent map",
                    lambda box: box[2] - box[0] < 900,
                    trigger=lambda: desktop.key("Super+t"),
                )
                outline(
                    desktop,
                    "the workspace 1 terminal lost focus after the silent map",
                    lambda box: box == anchor,
                    trigger=lambda: desktop.key("Super+t"),
                )
                show((0, 0, 3))
                outline(
                    desktop,
                    "workspace 1 lost focus",
                    lambda box: box == anchor,
                    trigger=lambda: desktop.key("Super+1"),
                )

                launch(stack, 1)
                outline(desktop, "late silent map took focus", lambda box: box == anchor)
                show((1, 0, 3))

            with deadline("closing the last app did not free its tile"):
                desktop.until_frame(lambda frame: tiles(frame, (1, 0, 0)))

            focus = outline(desktop, "first app did not retain focus after close")
            launch(stack, 3)

            with deadline("silent reopen did not reclaim its tile and preserve focus"):
                desktop.until_frame(
                    lambda frame: tiles(frame, (1, 0, 3)) and focused_bounds(frame) == focus
                )

            desktop.step("fill the vacant tile with a late Xwayland autostart")
            command = (
                "start = env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET alacritty "
                "--class journey-slot-2,journey-slot-2 -o window.opacity=1.0 "
                r'-o "colors.primary.background=\"#295caa\""'
            )
            header = "app journey-slot-2 {\n"

            with config_edit(
                desktop, lambda config: config.replace(header, header + command + "\n")
            ):
                with deadline("silent Xwayland start did not fill the middle tile"):
                    desktop.until_frame(
                        lambda frame: tiles(frame, (1, 2, 3)) and focused_bounds(frame) == focus
                    )

                outline(
                    desktop,
                    "the middle tile did not take focus",
                    lambda box: focus[2] < box[0] < anchor[2] - (anchor[2] - anchor[0]) // 3,
                    trigger=lambda: desktop.key("Super+Right"),
                )

                with deadline("closing the Xwayland app did not free the middle tile"):
                    desktop.until_frame(
                        lambda frame: tiles(frame, (1, 0, 3)),
                        trigger=lambda: desktop.key("Super+d"),
                    )
        finally:
            desktop.key("Super+1")


def x11_activation(desktop):
    desktop.step("keep focus and workspace when a silent X11 app asks to activate itself")
    script = Path(__file__).with_name("x11_activate.py")
    fifo = desktop.home / "x11-activate.fifo"
    os.mkfifo(fifo)
    rules = f"""
app journey-x11 {{
 workspace = 2
 silent = yes
 start = {sys.executable} {script} journey-x11 {fifo}
}}
"""

    with config_edit(desktop, lambda config: config + rules), ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        anchor = outline(desktop, "x11 activation anchor did not map")
        middle = ((anchor[0] + anchor[2]) // 2, (anchor[1] + anchor[3]) // 2)

        with deadline("the silent X11 window did not map on workspace 2"):
            desktop.until_frame(
                lambda frame: frame.pixel(*middle) == WHITE,
                trigger=lambda: desktop.key("Super+2"),
            )

        outline(
            desktop,
            "workspace 1 lost its terminal",
            lambda box: box == anchor,
            trigger=lambda: desktop.key("Super+1"),
        )
        started = time.monotonic_ns()

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")

        with deadline("wm did not treat the unfocused X11 activation as urgent"):
            wm_event(desktop, rb"x11 activation urgent", started)

        outline(
            desktop,
            "the X11 activation moved focus or workspace",
            lambda box: box == anchor,
            trigger=lambda: desktop.key("Super+1"),
        )

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")

        with deadline("the X11 window did not close"):
            desktop.until_frame(
                lambda frame: frame.pixel(*middle) != WHITE and focused_bounds(frame) is None,
                trigger=lambda: desktop.key("Super+2"),
            )

        outline(
            desktop,
            "workspace 1 lost its terminal after the X11 window closed",
            lambda box: box == anchor,
            trigger=lambda: desktop.key("Super+1"),
        )
