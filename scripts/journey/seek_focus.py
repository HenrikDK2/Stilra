"""Copy Seek calculations and return keyboard focus to the terminal behind Seek."""

import time

from directory_events import MOVED_TO, DirectoryEvents
from seek import answer_visible, event_value, fixture, mark, open_seek, position
from visuals import first_map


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

    with app(desktop, ["foot", "-a", "seek-journey-focus", "sh", terminal, focus]):
        first_map(desktop, rb'app_id=Some\("seek-journey-focus"\)', started)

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
