"""Verify Escape returns a carried window to the workspace where the overview opened."""

from contextlib import ExitStack

from drag_cadence import held_drag
from visuals import deadline, outline
from window_overview import GTK, tab
from window_tiling import FOOT, FOOT_MAP, client

RAIL_ACTIVE = (245, 165, 36)
RAIL_COLUMN = 26


def active_rail(frame, desktop):
    """Rows of the panel rail that mark the active workspace."""
    height = int(desktop.env["WM_BENCH_SIZE"].split("x")[1])

    return tuple(row for row in range(height) if frame.pixel(RAIL_COLUMN, row) == RAIL_ACTIVE)


def carry_escape_origin(desktop):
    desktop.step("cancel a carry overview with Escape and return to the workspace it opened on")

    with ExitStack() as stack:
        desktop.key("Super+4")
        stack.callback(desktop.key, "Super+1")
        client(stack, desktop, FOOT, FOOT_MAP)
        desktop.key("Super+5")
        client(stack, desktop, GTK, rb"(?i:minimize)")
        bounds = outline(desktop, "GTK window did not appear before its move")
        x, y = (bounds[0] + bounds[2]) // 2, bounds[1] + 24
        source = active_rail(desktop.until_frame(lambda frame: True), desktop)

        with held_drag(desktop, "left", (x, y)) as send:
            send(f"move {x + 42} {y + 28}")
            before = outline(
                desktop, "GTK did not move", lambda box: box != bounds and box[2] - box[0] < 1300
            )
            desktop.key("Super+4")
            send(f"move {x + 66} {y + 42}")
            moved = (before[0] + 24, before[1] + 14, before[2] + 24, before[3] + 14)
            outline(desktop, "GTK lost its grab during the switch", lambda box: box == moved)

            # The panel repaints after the workspace event; wait for the new rows.
            with deadline("panel rail did not show workspace 4 as active"):
                frame = desktop.until_frame(
                    lambda frame: active_rail(frame, desktop) not in ((), source)
                )

            origin = active_rail(frame, desktop)
            send("key 42 down")

            with deadline("carry overview did not leave the origin workspace"):
                desktop.until_frame(
                    lambda frame: active_rail(frame, desktop) != origin,
                    trigger=lambda: tab(send),
                )

            with deadline("Escape did not return the carried window to its origin"):
                desktop.until_frame(
                    lambda frame: active_rail(frame, desktop) == origin,
                    trigger=lambda: (send("key 1 down"), send("key 1 up")),
                )

            send("key 42 up")
