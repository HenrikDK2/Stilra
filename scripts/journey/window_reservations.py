"""Check numbered app tiles with real Wayland terminals."""

import os
import sys
import time
from contextlib import ExitStack
from pathlib import Path

from drag_cadence import held_drag
from visuals import BLUE, config_edit, deadline, focused_bounds, outline, wm_event
from window_tiling import FOOT, FOOT_MAP, client
from zone_colors import tinted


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
                lift_and_drop(desktop, anchor, palette, tiles)
                outline(
                    desktop,
                    "the middle tile did not take focus after the drop",
                    lambda box: focus[2] < box[0] < anchor[2] - (anchor[2] - anchor[0]) // 3,
                    trigger=lambda: desktop.key("Super+Right"),
                )

                with deadline("closing the Xwayland app did not re-tile the rest"):
                    desktop.until_frame(
                        # The first tile widens past the old middle third.
                        lambda frame: (
                            halves(frame, anchor, palette, (1, 3))
                            and frame.pixel(
                                anchor[0] + (anchor[2] - anchor[0]) * 45 // 100,
                                (anchor[1] + anchor[3]) // 2,
                            )
                            == palette[1]
                        ),
                        trigger=lambda: desktop.key("Super+d"),
                    )
        finally:
            desktop.key("Super+1")


def halves(frame, anchor, palette, slots, y=None):
    left, top, right, bottom = anchor
    width = right - left + 1
    y = (top + bottom) // 2 if y is None else y

    return all(
        frame.pixel(left + width * (2 * i + 1) // 4, y) == palette[slot]
        for i, slot in enumerate(slots)
    )


def lift_and_drop(desktop, anchor, palette, tiles):
    desktop.step("lift a numbered tile, re-tile the rest, and drop it back into its slot")
    left, top, right, bottom = anchor
    width = right - left + 1
    high = top + 40

    with held_drag(desktop, "left", (left + width // 6, (top + bottom) // 2)) as send:
        send(f"move {left + width // 6} {bottom - 1}")

        with deadline("lifting the first tile did not re-tile the other two"):
            desktop.until_frame(lambda frame: halves(frame, anchor, palette, (2, 3), high))

        before = desktop.until_frame(lambda frame: True)
        send("key 42 down")
        send("key 42 up")
        send(f"move {left + width // 6} {bottom - 2}")

        def previewed(frame):
            # The zone fills the first third, not the halfway split.
            def at(percent):
                x = left + width * percent // 100
                return frame.pixel(x, high), before.pixel(x, high)

            return all(tinted(*at(p)) for p in (10, 20, 28)) and not any(
                tinted(*at(p)) for p in (38, 45, 55)
            )

        with deadline("Shift preview did not cover the vacated first slot"):
            desktop.until_frame(previewed)

    with deadline("drop did not claim the first slot"):
        desktop.until_frame(lambda frame: tiles(frame, (1, 2, 3)))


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
        # Workspace pills sit in the rail above the clock, left of the tiles.
        shown = desktop.until_frame(lambda frame: True)
        rail = (0, 0, anchor[0], shown.height // 8)
        before = shown.crop(*rail)

        with open(fifo, "wb") as trigger:
            trigger.write(b"x")

        with deadline("wm did not treat the unfocused X11 activation as urgent"):
            wm_event(desktop, rb"x11 activation urgent", started)

        # Wait for the urgent pill, the visible effect, and judge focus on that very frame.
        # A key press cannot stand in: the stay-put workspace repaints nothing for it, and the
        # pill frame can land before a fresh frame stream opens.
        outline(
            desktop,
            "the X11 activation moved focus or workspace",
            lambda box: box == anchor,
            frame_ready=lambda frame: frame.crop(*rail).max_difference(before) > 0,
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
