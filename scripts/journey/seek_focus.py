"""Copy Seek calculations and return keyboard focus to the terminal behind Seek."""

import time
from contextlib import ExitStack

from directory_events import MOVED_TO, DirectoryEvents
from seek import answer_visible, event_value, fixture, mark, open_seek, position
from session_io import log_lines
from layout_flow import FOCUS
from visuals import assert_outline, deadline, first_map, window_outline


def steady_focus(desktop, debug):
    """Seek borrows the keyboard; the focused window keeps its active outline and state."""
    desktop.step("open and dismiss Seek over the focused terminal without deactivating it")
    baseline = desktop.until_frame(lambda frame: window_outline(frame, FOCUS) is not None)
    bounds = window_outline(baseline, FOCUS)
    area = (*position(baseline, 280, 24), 16, 16)
    seen = len(debug.read_bytes().splitlines())

    def seek_shown(frame):
        assert_outline(frame, bounds, FOCUS)
        return frame.crop(*area).max_difference(baseline.crop(*area)) > 2

    def seek_gone(frame):
        return not seek_shown(frame)

    with deadline("Seek did not open and close over the focused terminal"):
        desktop.until_frame(seek_shown, trigger=lambda: desktop.key("Super+space"))
        desktop.until_frame(seek_gone, trigger=lambda: desktop.key("Escape"))

    configures = []

    with ExitStack() as stack, deadline("terminal did not get its keyboard back"):
        for index, row in enumerate(log_lines(debug, stack)):
            if index < seen:
                continue

            if b"xdg_toplevel#" in row and b".configure(" in row:
                configures.append(row)
            elif b"wl_keyboard#" in row and b".enter(" in row:
                break

    assert not configures, f"Seek reconfigured the focused terminal: {configures}"


def clipboard_and_focus(desktop, app, root):
    desktop.step("calculate, copy by pointer and keyboard, then rapidly dismiss to the terminal")
    copied = root / "copied"
    focus = root / "focus"
    monitor = fixture(
        root,
        "clipboard",
        'value=$(cat)\ncase "$value" in 120|81) '
        'printf "%s" "$value" > "$1.tmp"; mv "$1.tmp" "$1";; esac\n',
    )
    terminal = fixture(
        root,
        "terminal",
        'read -r value; printf "%s" "$value" > "$1.tmp"; mv "$1.tmp" "$1"; read -r value\n',
    )
    started = time.monotonic_ns()
    debug = root / "focus.wayland"
    argv = ["env", "WAYLAND_DEBUG=1", "foot", "-a", "seek-journey-focus", "sh", terminal, focus]

    with debug.open("wb") as stderr, app(desktop, argv, stderr=stderr):
        first_map(desktop, rb'app_id=Some\("seek-journey-focus"\)', started)
        steady_focus(desktop, debug)

        with app(desktop, ["wl-paste", "--watch", "sh", monitor, copied]):
            open_seek(desktop)
            settled = desktop.until_frame(lambda _: True)
            desktop.text("12*(7+3)")
            frame = desktop.until_frame(lambda frame: answer_visible(frame, settled))

            with DirectoryEvents(root, MOVED_TO) as events:
                x, y = position(frame, 498, 35)
                desktop.pointer(f"move {x} {y}", "button left down", "button left up")
                assert event_value(copied, events) == "120"

            open_seek(desktop)
            blank = desktop.until_frame(lambda _: True)
            desktop.text("8*8")
            frame = desktop.until_frame(lambda frame: answer_visible(frame, blank))
            right, y = position(frame, 225, 35)
            left, _ = position(frame, 58, 35)
            desktop.pointer(
                f"move {right} {y}", "button left down", f"move {left} {y}", "button left up"
            )

            with DirectoryEvents(root, MOVED_TO) as events:
                desktop.key("9", "Shift+8", "9", "Return")
                assert event_value(copied, events) == "81"

        baseline = desktop.until_frame(lambda _: True)
        open_seek(desktop)
        desktop.text("quasar photo")
        frame = desktop.until_frame(mark)
        x, y = position(frame, 460, 98)
        desktop.pointer(f"move {x} {y}", "scroll down 8")
        desktop.until_frame(lambda frame: not mark(frame))
        desktop.pointer("scroll up 8")
        desktop.until_frame(mark)
        desktop.key("Down")
        desktop.until_frame(lambda frame: mark(frame, 1) and not mark(frame))
        desktop.key("Up")
        desktop.until_frame(mark)
        desktop.key("Escape")
        area = (*position(baseline, 280, 24), 16, 16)
        desktop.golden(area, baseline.crop(*area), tolerance=2)
        open_seek(desktop)
        desktop.key("f", "Down", "Up", "Escape")
        desktop.golden(area, baseline.crop(*area), tolerance=2)

        with DirectoryEvents(root, MOVED_TO) as events:
            desktop.key("x", "Return")
            assert event_value(focus, events) == "x"
