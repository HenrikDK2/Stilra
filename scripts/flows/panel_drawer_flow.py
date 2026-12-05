"""Panel drawer pixels in a private headless session."""

import subprocess
from contextlib import closing

from flow_session import BIN, line, scratch, session
from panel_app_flow import config
from panel_audio_fixture import connected, endpoint
from panel_fixture import HEIGHT, Pointer, started
from panel_geometry import chevron_center
from session_io import dump_frame, recorded_frames


def frame(current):
    return dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]


def pixel(frame, x, y, width):
    start = 3 * (width * y + x)

    return frame[start : start + 3]


def hover(current, x, y):
    command = [BIN / "wm-bench", "pointer", "move", x, y]
    assert current.process(command, stdout=subprocess.DEVNULL).wait() == 0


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


def glass_until(current, panel, closed, width, height, reached):
    """Blocks on panel frames until the glass top satisfies `reached`; returns frame and top.

    One damage line can come with several frames (row, then card), so the first frame
    after it is not always the one that shows the change.
    """
    while True:
        shot = frame(current)
        top = glass_top(shot, closed, width, height)

        if reached(top):
            return shot, top

        line(panel.stderr, b"panel-frame-ready")


def band(shot, top, width):
    """Pixels sampled over the first dashboard row (14 px below the glass top, 44 px tall)."""
    return [pixel(shot, x, y, width) for y in range(top + 14, top + 58) for x in range(94, 398, 6)]


def panel_drawer_tiles():
    """A hotplugged sink adds the volume row above the wm color controls."""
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
        color = frame(current)
        top = glass_top(color, closed, width, height)
        bare = band(color, top, width)

        # No device, no tile: a hotplugged sink adds the volume row in place.
        with connected(listener) as pulse:
            line(panel.stderr, b"panel-frame-ready")
            shot = frame(current)
            row_top = glass_top(shot, closed, width, height)

            if row_top == top:
                # The device change and the glass resize paint as two frames.
                line(panel.stderr, b"panel-frame-ready")
                shot = frame(current)
                row_top = glass_top(shot, closed, width, height)

            assert band(shot, row_top, width) != bare

            # One 40 px slider and an 8 px gap, no room reserved for a detail.
            assert row_top == top - 48

            # The row's chevron expands the detail card inline, Escape closes it.
            click(current, "378", str(row_top + 34))
            line(panel.stderr, rb"wl_surface.*damage\((94|0),")
            line(panel.stderr, b"panel-frame-ready")

            # The card opens under the row: the glass grows by the card height.
            shot, detail_top = glass_until(
                current, panel, closed, width, height, lambda top: top < row_top - 60
            )
            current.send("Escape")
            line(panel.stderr, rb"wl_surface.*damage\((94|0),")
            line(panel.stderr, b"panel-frame-ready")
            pulse.update(16384)

        # The card folds and the row goes: the frame that shows both is not the first.
        while band(frame(current), top, width) != bare:
            line(panel.stderr, b"panel-frame-ready")

        current.send("Escape")
        current.finish()


def panel_drawer_pixels():
    """The dashboard opens from the status group and shows the wm color controls."""
    size = "640x720"
    env = {"WM_BENCH_SIZE": size, "WAYLAND_DEBUG": "client"}

    with session("--size", size, config=config("2367ba"), env=env) as current:
        line(current.wm.stderr, rb"wl_buffer.*release")
        closed = frame(current)
        current.send("Super+s")
        line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 412,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        opened = frame(current)
        # Drawer glass covers the desktop below the first color control.
        top = glass_top(opened, closed, 640, 720)
        assert pixel(opened, 250, top + 20, 640) != pixel(closed, 250, top + 20, 640)
        current.send("Escape")
        line(current.wm.stderr, rb"wl_surface.*damage\(0, 0, 72,")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert pixel(frame(current), 250, 300, 640) == pixel(closed, 250, 300, 640)
        current.finish()


def panel_calendar_pixels():
    """The rail clock opens a calendar popup; month buttons and Today move the shown month."""
    width, height = 416, 520
    size = f"{width}x{height}"
    env = {"WM_BENCH_SIZE": size, "WAYLAND_DEBUG": "client"}
    popup = rb"wl_surface.*damage\(0, 0, 316, 340\)"
    accent = bytes.fromhex("e8930c")
    top = height - 340

    def accent_cells(shot):
        # Today's cell is the only accent fill inside the month grid.
        return sum(
            shot[3 * (width * y + 90) : 3 * (width * y + 400)].count(accent)
            for y in range(top + 140, top + 320)
        )

    with session("--size", size, config=config("2367ba"), env=env) as current:
        cursor = Pointer(current)
        line(current.wm.stderr, rb"wl_buffer.*release")
        closed = frame(current)
        current.send("Super+n")
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        december = frame(current)
        assert december != closed
        assert accent_cells(december) > 100

        # The popup sits at the bottom edge: its month buttons are 98 px below its top.
        cursor.move((358, top + 112))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        cursor.click((358, top + 112))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        january = frame(current)
        assert january != december
        assert accent_cells(january) == 0

        # The Today pill appears away from the current month and returns to it.
        cursor.move((279, top + 112))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        cursor.click((279, top + 112))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert accent_cells(frame(current)) > 100

        # Scroll over the grid in both directions.
        cursor.move((200, top + 205))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")

        for direction, today in (("down", False), ("up", True)):
            cursor.run(f"scroll {direction} 1")
            line(current.wm.stderr, popup)
            line(current.wm.stderr, rb"wl_buffer.*release")
            assert (accent_cells(frame(current)) > 100) == today

        # Pick an in-month day. Moving away leaves its selection ring until a click.
        cursor.click((200, top + 205))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        cursor.move((120, top + 40))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        selected = frame(current)

        cursor.click((120, top + 40))
        line(current.wm.stderr, popup)
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert frame(current) != selected

        current.send("Escape")
        line(current.wm.stderr, rb"xdg_popup.*destroy")
        line(current.wm.stderr, rb"wl_buffer.*release")
        assert pixel(frame(current), 250, top + 220, width) == pixel(closed, 250, top + 220, width)
        current.finish()


def panel_outside_click():
    """Outside presses dismiss popups over both the desktop and transparent panel."""
    with (
        scratch("wm-frames-") as directory,
        closing(recorded_frames(directory)) as frames,
        started("nm", extra_env={"WM_TEST_ANIMATION_FRAMES": str(directory)}) as fixture,
    ):
        shots = (ppm.split(b"\n255\n", 1)[1] for ppm in frames)
        desktop = next(shot for shot in shots if fixture.has_icon(shot, chevron_center(HEIGHT)))
        calendar = (250, 600)
        outside = (600, 300)

        def changed(shot, point):
            return fixture.pixel(shot, *point) != fixture.pixel(desktop, *point)

        def wait_visible(point, visible):
            # Popup commits and destruction can redraw wm without a panel frame callback.
            next(shot for shot in shots if changed(shot, point) == visible)

        fixture.key("Super+n")
        wait_visible(calendar, True)
        fixture.pointer.move(outside)
        assert changed(fixture.frame(), calendar)
        fixture.pointer.click(outside)
        wait_visible(calendar, False)

        dashboard = (240, 680)

        for point in (outside, (250, 150)):
            fixture.key("Super+s")
            wait_visible(dashboard, True)
            fixture.pointer.click(point)
            wait_visible(dashboard, False)
