"""The focus mark of a window that changes tile leaves no stale pixels behind.

The default `handle` focus style draws a bar that grows above the window's top edge, so
anything that moves a tile (animated float toggle, retile, workspace slide, edge resize)
must damage that strip too. Stale strips persist, so after each change settles the frame
holds exactly the focused window's own bands of the focus color: one for the handle,
two for the outline.
"""

import time
from contextlib import ExitStack

from drag_cadence import held_drag
from visuals import TEST_TIME_SCALE, config_edit, outline
from window_move_trails import GLASS, audited, bands, newest, style_edit
from window_tiling import FOOT, FOOT_MAP, client

SDR = bytes((253, 19, 183))
SETTLE = 0.48 * TEST_TIME_SCALE + 0.6
ANIMATED = """
animations {
 enabled = yes
 open = off
 close = off
 focus = off
 retile = linear 240ms
 workspace = linear 240ms
}
layout equal {
 columns = 1 1
}
layout uneven {
 columns = 1 3
}
"""
# Pointer coordinates stay on screen: inward first, then back out.
RESIZE = [(8, 8)] * 5 + [(-4, -4)] * 5 + [(20, 0)] * 3 + [(-20, 10)] * 3 + [(0, -10)] * 3


def settled(desktop, color, style, what):
    """The newest frame holds only the focused window's own bands."""
    time.sleep(SETTLE)
    expected = 1 if style == "handle" else 2
    found = bands(newest(desktop), color)
    assert len(found) == expected, f"{what}: {style} bands {found}, expected {expected}"


def float_toggle(desktop, style, color):
    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)

        for step in ("float", "tile", "float", "tile"):
            desktop.key("Super+t")
            settled(desktop, color, style, f"animated {step}")


def retile(desktop, style, color):
    with ExitStack() as stack:
        for name in ("journey-a", "journey-b"):
            client(stack, desktop, [*FOOT, "-a", name], name.encode())

        for step in ("uneven", "equal", "uneven"):
            desktop.key("Super+Tab")
            settled(desktop, color, style, f"retile {step}")


def workspaces(desktop, style, color):
    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)

        for digit in "2121":
            desktop.key(f"Super+{digit}")
            time.sleep(SETTLE)

        settled(desktop, color, style, "workspace round trip")


def resize(desktop, style, color):
    with ExitStack() as stack:
        client(stack, desktop, FOOT, FOOT_MAP)
        desktop.key("Super+t")

        with config_edit(desktop, style_edit("outline")):
            left, top, right, bottom = outline(desktop, "foot did not float")

        for corner in ((left + 24, top + 24), (right - 24, top + 24)):
            x, y = corner

            with held_drag(desktop, "right", corner) as send:
                for dx, dy in RESIZE:
                    x, y = x + dx, y + dy
                    send(f"move {x} {y}")

            settled(desktop, color, style, f"resize from {corner}")


SCENARIOS = {
    "float": float_toggle,
    "retile": retile,
    "workspace": workspaces,
    "resize": resize,
}


def handle_damage(desktop):
    for name, scenario in SCENARIOS.items():
        desktop.step(f"{name}: no stale focus mark after the tile changes")

        for style in ("handle", "outline"):
            with config_edit(desktop, style_edit(style, ANIMATED)):
                scenario(desktop, style, SDR)

    desktop.step("resize behind a translucent blurred window")

    with config_edit(desktop, style_edit("handle", ANIMATED + GLASS)), ExitStack() as stack:
        client(
            stack, desktop, ["alacritty", "--class", "journey-glass", "-e", "cat"], b"journey-glass"
        )
        resize(desktop, "handle", SDR)

    audited(desktop)
