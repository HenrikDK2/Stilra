"""Panel drawer pixels in a private headless session."""

import subprocess

from flow_session import BIN, line, session
from panel_app_flow import config
from panel_audio_fixture import connected, endpoint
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


def glass_top(opened, closed, width, height):
    """First row of the drawer glass: where the open frame leaves the closed one."""
    for y in range(height):
        if pixel(opened, 250, y, width) != pixel(closed, 250, y, width):
            return y

    raise AssertionError("no drawer glass")


def panel_drawer_tiles():
    """Drawer tiles exist only with their device; a hotplugged sink adds the volume row."""
    size = "640x720"
    width, height = 640, 720
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with session("--size", size, env=env) as current, endpoint(current) as listener:
        path = current.path / "panel-config"
        path.write_text(config("2367ba"))
        panel = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path], stderr=subprocess.PIPE
        )
        line(panel.stderr, b"panel-frame-ready")
        closed = frame(current)
        current.send("Super+s")
        line(panel.stderr, rb"wl_surface.*damage\(0, 0, 412,")
        line(panel.stderr, b"panel-frame-ready")
        bare = glass_top(frame(current), closed, width, height)

        # No device, no tile: the sinkless drawer keeps no slider rows.
        with connected(listener) as pulse:
            line(panel.stderr, rb"wl_surface.*damage\(0, 0, 412,")
            line(panel.stderr, b"panel-frame-ready")
            with_volume = glass_top(frame(current), closed, width, height)
            # One 36 px slider row plus its 4 px gap; the other tiles stay packed.
            assert bare - with_volume == 40, (bare, with_volume)
            pulse.update(16384)

        line(panel.stderr, rb"wl_surface.*damage\(0, 0, 412,")
        line(panel.stderr, b"panel-frame-ready")
        assert glass_top(frame(current), closed, width, height) == bare
        current.send("Escape")
        current.finish()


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
        top = glass_top(clock, closed, 640, 720)
        assert pixel(clock, 250, top + 20, 640) != pixel(closed, 250, top + 20, 640)
        # The cell column depends on the date, so look for the accent anywhere in the grid.
        accent = bytes.fromhex("e8930c")
        rows = range(top + 80, top + 300)
        grid = [pixel(clock, x, y, 640) for y in rows for x in range(130, 400)]
        assert grid.count(accent) > 100

        # Chevron click expands the detail card inline over the calendar.
        click(current, "391", str(top + 330))
        line(current.wm.stderr, rb"wl_surface.*damage\(94,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        detail = frame(current)
        popover = bytes.fromhex("493366")
        assert popover in [pixel(detail, 250, y, 640) for y in range(top + 80, top + 300)]

        current.send("Escape")
        line(current.wm.stderr, rb"wl_surface.*damage\(94,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert frame(current) != detail
        current.send("Escape")
        line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 72,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert pixel(frame(current), 250, 300, 640) == pixel(closed, 250, 300, 640)
        current.finish()
