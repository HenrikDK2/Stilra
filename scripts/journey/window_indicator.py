"""Verify the focus indicator: keyboard focus shows it briefly, pointer focus never does."""

from contextlib import ExitStack
import re
import time

from visuals import config_edit, deadline, focused_bounds, outline
from window_tiling import FOOT, client

PROBE_SECONDS = 2


def indicator_mode(mode):
    def edit(config):
        return re.sub(r"(?m)^focus-indicator\s*=.*$", f"focus-indicator = {mode}", config)

    return edit


def shown(frame):
    return focused_bounds(frame) is not None


def hidden(frame):
    return focused_bounds(frame) is None


def appears(desktop, message, trigger):
    with deadline(message):
        frame = desktop.until_frame(shown, trigger=trigger)

    return focused_bounds(frame)


def fades(desktop, message):
    with deadline(message, 6):
        desktop.until_frame(hidden)


def stays_hidden(desktop, message, trigger):
    """No frame shows the indicator for PROBE_SECONDS after `trigger`."""
    try:
        with deadline(message, PROBE_SECONDS):
            desktop.until_frame(shown, trigger=trigger)
    except AssertionError:
        return

    raise AssertionError(message)


def focus_indicator(desktop):
    desktop.step("show the focus indicator after keyboard focus, never after pointer focus")

    with ExitStack() as stack:
        for name in ("journey-indicator-a", "journey-indicator-b"):
            client(stack, desktop, [*FOOT, "-a", name], name.encode())

        # The journey config shows the indicator always, which makes tiles findable.
        outline(desktop, "terminals did not tile", lambda box: box[2] - box[0] < 1100)
        stack.enter_context(config_edit(desktop, indicator_mode("context")))
        fades(desktop, "opening a window left the indicator showing")

        # The newest window takes the left master tile, so focus starts on the left.
        press = lambda combo: lambda: desktop.key(combo)
        right = appears(desktop, "Super+Right did not show the indicator", press("Super+Right"))
        fades(desktop, "keyboard focus indicator did not fade out")
        left = appears(desktop, "Super+Left did not show the indicator", press("Super+Left"))
        fades(desktop, "keyboard focus indicator did not fade after Super+Left")
        assert left != right, (left, right)

        center = ((right[0] + right[2]) // 2, (right[1] + right[3]) // 2)
        stays_hidden(
            desktop,
            "pointer focus showed the indicator",
            lambda: desktop.pointer(f"move {center[0]} {center[1]}"),
        )
        moved = appears(
            desktop,
            "pointer did not move focus to the right tile",
            lambda: desktop.key("Super+Left"),
        )
        assert moved == left, (moved, left)
        fades(desktop, "indicator did not fade after Super+Left")

        desktop.step("hold the WM modifier to keep the indicator visible")
        appears(desktop, "holding Super did not show the indicator", press("down:code125"))
        stays_hidden_inverse(desktop)
        desktop.key("up:code125")
        fades(desktop, "releasing Super did not fade the indicator")

    desktop.step("show nothing when the focus indicator is disabled")

    with config_edit(desktop, indicator_mode("off")), ExitStack() as stack:
        client(stack, desktop, [*FOOT, "-a", "journey-indicator-c"], b"journey-indicator-c")
        stays_hidden(desktop, "disabled indicator showed", lambda: desktop.key("Super+Right"))
        stays_hidden(desktop, "disabled indicator showed with Super held", press("down:code125"))
        desktop.key("up:code125")


def stays_hidden_inverse(desktop):
    """The indicator is still visible well after the brief display would have ended."""
    time.sleep(1.5)
    frame = desktop.until_frame(lambda frame: True)
    assert shown(frame), "held modifier let the indicator fade"
