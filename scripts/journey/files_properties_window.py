"""Open and locate the Files Properties window in journey frames."""

import time

from visuals import deadline, first_map

BACKGROUND = bytes.fromhex("14161c")


def properties_origin(frame):
    line = BACKGROUND * 540

    for y in range(frame.height):
        x = frame.row(y).find(line)

        if x >= 0:
            return x // 3, y

    return None


def height(line):
    """The window height a files-properties-frame trace reports."""
    return int(line.split(b"height=")[1].split()[0])


def open_properties(desktop, *selection):
    started = time.monotonic_ns()
    desktop.key(*selection, "Alt+Return")

    with deadline("Properties did not open a new window"):
        first_map(desktop, rb'app_id=Some\("files"\)', started)
