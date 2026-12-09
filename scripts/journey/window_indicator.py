"""Verify the focus indicator: keyboard and pointer focus changes show it briefly."""

from contextlib import ExitStack, closing
import re
import time

from input_devices import Pad
import vclock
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
    desktop.step("show the focus indicator after keyboard and pointer focus changes")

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
        desktop.step("show the indicator for pointer focus to another window, not the same one")
        moved = appears(
            desktop,
            "pointer focus to the right tile did not show the indicator",
            lambda: desktop.pointer(f"move {center[0]} {center[1]}"),
        )
        assert moved == right, (moved, right)
        fades(desktop, "pointer focus indicator did not fade")
        stays_hidden(
            desktop,
            "re-clicking the focused window showed the indicator",
            lambda: desktop.pointer(
                f"move {center[0]} {center[1]}", "button left down", "button left up"
            ),
        )
        moved = appears(
            desktop,
            "Super+Left did not show the indicator",
            lambda: desktop.key("Super+Left"),
        )
        assert moved == left, (moved, left)
        fades(desktop, "indicator did not fade after Super+Left")

        desktop.step("hold the WM modifier to keep the indicator visible")
        appears(desktop, "holding Super did not show the indicator", press("down:code125"))
        stays_hidden_inverse(desktop)
        desktop.key("up:code125")
        fades(desktop, "releasing Super did not fade the indicator")

        workspace_switch(desktop, stack)

    desktop.step("show nothing when the focus indicator is disabled")

    with config_edit(desktop, indicator_mode("off")), ExitStack() as stack:
        client(stack, desktop, [*FOOT, "-a", "journey-indicator-c"], b"journey-indicator-c")
        stays_hidden(desktop, "disabled indicator showed", lambda: desktop.key("Super+Right"))
        stays_hidden(desktop, "disabled indicator showed with Super held", press("down:code125"))
        desktop.key("up:code125")

    desktop.step("show nothing for pointer focus in a single-window workspace")

    with config_edit(desktop, indicator_mode("context")), ExitStack() as stack:
        client(stack, desktop, [*FOOT, "-a", "journey-indicator-d"], b"journey-indicator-d")
        fades(desktop, "opening a window left the indicator showing")
        stays_hidden(
            desktop,
            "single window showed the indicator on click",
            lambda: desktop.pointer("move 400 400", "button left down", "button left up"),
        )


def workspace_switch(desktop, stack):
    """Workspace bindings are keyboard focus changes: the new focus shows the indicator."""
    desktop.step("show the focus indicator on the focused window after a workspace switch")
    first = focused_bounds(desktop.until_frame(lambda frame: True))
    desktop.key("Super+4")
    stack.callback(desktop.key, "Super+1")

    for name in ("journey-indicator-e", "journey-indicator-f"):
        client(stack, desktop, [*FOOT, "-a", name], name.encode())

    fades(desktop, "opening windows on workspace 4 left the indicator showing")
    # Remember the right tile there, so the two workspaces focus different tiles.
    desktop.key("Super+Right")
    fades(desktop, "focus change on workspace 4 did not fade")
    back = lambda combo: lambda: desktop.key(combo)
    appears(desktop, "Super+1 did not show the indicator", back("Super+1"))
    fades(desktop, "workspace switch indicator did not fade")
    second = appears(desktop, "Super+4 did not show the indicator", back("Super+4"))
    assert second != first, (second, first)
    fades(desktop, "workspace switch back indicator did not fade")

    desktop.key("Super+1")
    fades(desktop, "workspace switch indicator did not fade before the swipe")
    swiped = appears(
        desktop, "swipe to workspace 4 did not show the indicator", lambda: swipe_left(desktop)
    )
    assert swiped is not None
    fades(desktop, "swipe indicator did not fade")

    desktop.step("show the indicator after clicking workspace 4 in the panel")
    appears(desktop, "Super+1 did not show the indicator", back("Super+1"))
    fades(desktop, "workspace switch indicator did not fade before the panel click")
    clicked = appears(
        desktop,
        "panel click on workspace 4 did not show the indicator",
        lambda: desktop.pointer("move 40 90", "button left down", "button left up"),
    )
    assert clicked is not None
    fades(desktop, "panel click indicator did not fade")

    desktop.step("keep the indicator hidden after switching to a single-window workspace")
    desktop.key("Super+2")
    client(stack, desktop, [*FOOT, "-a", "journey-indicator-g"], b"journey-indicator-g")
    appears(desktop, "Super+1 did not show the indicator", back("Super+1"))
    fades(desktop, "switching back did not fade before the single-window probe")
    stays_hidden(
        desktop,
        "single-window workspace switch showed the indicator",
        lambda: desktop.key("Super+2"),
    )

    desktop.step("keep the active outline on the focused window after a switch in always mode")
    desktop.key("Super+1")

    with config_edit(desktop, indicator_mode("always")):
        home = focused_bounds(desktop.until_frame(lambda frame: focused_bounds(frame) is not None))
        assert home != second, (home, second)

        for combo, expected in (("Super+4", second), ("Super+1", home)):
            with deadline(f"{combo} did not move the always outline to the focused window"):
                desktop.until_frame(
                    lambda frame: focused_bounds(frame) == expected,
                    trigger=lambda combo=combo: desktop.key(combo),
                )

        desktop.key("Super+1")


def swipe_left(desktop):
    """Three-finger swipe left: the journey config binds it to workspace 4."""
    with closing(Pad(desktop.home / "touchpad")) as pad:
        start = time.monotonic_ns() // 1000
        fingers = [(0, 400, 250), (1, 550, 300), (2, 700, 250)]
        pad.down(start, *fingers)

        for index in range(1, 5):
            pad.move(start + index * 10000, *((slot, x - 65 * index, y) for slot, x, y in fingers))

        pad.up(start + 45000, 0, 1, 2)


def stays_hidden_inverse(desktop):
    """The indicator is still visible well after the brief display would have ended."""
    vclock.sleep(1.5)
    frame = desktop.until_frame(lambda frame: True)
    assert shown(frame), "held modifier let the indicator fade"
