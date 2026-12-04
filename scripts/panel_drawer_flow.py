"""Panel drawer pixels in a private headless session."""

import subprocess

from flow_session import BIN, line, session
from panel_app_flow import config
from session_io import dump_frame


def frame(current):
    return dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]


def pixel(frame, x, y, width):
    start = 3 * (width * y + x)

    return frame[start : start + 3]


def click(current, x, y):
    for action in (["move", x, y], ["button", "left", "down"], ["button", "left", "up"]):
        command = [BIN / "wm-bench", "pointer", *action]
        pointer = current.process(command, stdout=subprocess.DEVNULL)
        assert pointer.wait() == 0


def panel_drawer_pixels():
    size = "640x720"
    env = {"WM_BENCH_SIZE": size, "WAYLAND_DEBUG": "client"}

    with session("--size", size, config=config("2367ba"), env=env) as current:
        line(current.wm.stderr, rb"wl_buffer.*release")
        closed = frame(current)
        current.send("Super+n")
        line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 412,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        clock = frame(current)
        # Drawer glass covers the desktop; today's calendar cell is accent filled.
        assert pixel(clock, 250, 300, 640) != pixel(closed, 250, 300, 640)
        # The cell column depends on the date, so look for the accent anywhere in the grid.
        accent = bytes.fromhex("e8930c")
        grid = [pixel(clock, x, y, 640) for y in range(150, 320) for x in range(130, 400)]
        assert grid.count(accent) > 100

        # Chevron click expands the detail card inline over the calendar.
        click(current, "391", "434")
        line(current.wm.stderr, rb"wl_surface.*damage\(94,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        detail = frame(current)
        assert pixel(detail, 250, 200, 640) == bytes.fromhex("493366")

        current.send("Escape")
        line(current.wm.stderr, rb"wl_surface.*damage\(94,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert frame(current) != detail
        current.send("Escape")
        line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 72,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert pixel(frame(current), 250, 300, 640) == pixel(closed, 250, 300, 640)
        current.finish()
