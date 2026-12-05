"""App tile tooltip, context menu, pinning and wheel steps in a private headless session."""

import re
import shlex
import subprocess as sp

from flow_session import BIN, line, scratch, session
from panel_drawer_flow import click, frame, hover, pixel
from panel_fixture import Pointer
from panel_rail_flow import (
    APP,
    CENTER_X,
    FONT,
    HELPER,
    MARGIN,
    SIZE,
    WIDTH,
    WINDOW,
    pill_y,
    settle,
    tile_y,
    window_visible,
)

ROW = 28
PADDING = 6
# Popup body: 70 px right of the rail origin, after a 12 px notch.
BODY_X = MARGIN + 70 + 12


def pointer(current, *action):
    command = [BIN / "wm-bench", "pointer", *action]

    assert current.process(command, stdout=sp.DEVNULL).wait() == 0


def wait_popup(panel, size):
    """Wait for the first frame of the newly created popup of this size."""
    stream = panel.stderr
    line(stream, rb"xdg_positioner@\d+\.set_size\(%d, %d\)" % size)
    role = re.compile(rb"get_xdg_surface\((xdg_surface@\d+), (wl_surface@\d+)\)")
    xdg, surface = role.search(line(stream, role.pattern)).groups()
    create = re.compile(re.escape(xdg) + rb"\.get_popup\((xdg_popup@\d+),")
    popup = create.search(line(stream, create.pattern))[1]
    dismissed = re.escape(popup) + rb"\.popup_done,"
    request = re.escape(surface) + rb"\.frame\((wl_callback@\d+)\)"
    event = line(stream, request + b"|" + dismissed)
    match = re.search(request, event)
    assert match, event
    done = re.escape(match[1]) + rb"\.done,"
    event = line(stream, done + b"|" + dismissed)
    assert re.search(done, event), event

    return popup


def row_y(tile, rows, row):
    """Screen y of the center of menu row `row` for a tile centered at `tile`."""
    top = int(tile) - (rows * ROW + 2 * PADDING) // 2

    return str(top + PADDING + row * ROW + ROW // 2)


def wait_windows(panel, count):
    """Blocks until the panel's rail reflects `count` windows, then the repaint reaches wm."""
    line(panel.stderr, rb"^desktop windows %d$" % count)
    settle(panel, b"redraw")


def popup_differs(before, after, tile):
    """True when the popup body area right of the rail changed."""
    x = BODY_X + 6

    return any(
        pixel(before, x, int(tile) + dy, WIDTH) != pixel(after, x, int(tile) + dy, WIDTH)
        for dy in range(-20, 20, 4)
    )


def install_app(share, quiet=False):
    command = shlex.join([str(HELPER), str(WINDOW), "--app-id", APP])

    # Keep client diagnostics out of the panel's protocol event stream.
    if quiet:
        command = f'/bin/sh -c "exec {command} 2>/dev/null"'

    (share / "applications" / f"{APP}.desktop").write_text(
        f"[Desktop Entry]\nName=Rail\nType=Application\nExec={command}\n"
    )


def start_panel(current, share, installed=True, debug=False):
    (share / "applications").mkdir()

    if installed:
        install_app(share, quiet=debug)

    config = current.path / "panel-config"
    config.write_text(f"panel {{\n    font = {FONT}\n    mono = {FONT}\n    dock = {APP}\n}}\n")
    panel = current.process(
        [BIN / "panel", "--config", config],
        env={
            "HOME": str(share / "home"),
            "XDG_DATA_HOME": str(share / "data-home"),
            "XDG_DATA_DIRS": str(share),
            "XDG_CACHE_HOME": str(current.path / "cache"),
            "WM_TEST_TIME_SCALE": "100",
            "WAYLAND_DEBUG": "1" if debug else None,
        },
        stderr=sp.PIPE,
    )

    return panel, config


def panel_rail_menu():
    size = "320x480"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with scratch("rail-menu-") as share, session("--size", size, env=env) as current:
        panel, config = start_panel(current, share, debug=True)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)
        app = (CENTER_X, tile)
        row_x = BODY_X + 100
        cursor = Pointer(current)
        idle = frame(current)

        def menu(rows):
            cursor.click(app, "right")

            return wait_popup(panel, (252, rows * ROW + 2 * PADDING))

        # Hovering a tile shows its tooltip after a delay.
        cursor.move(app)
        wait_popup(panel, (132, 52))
        assert popup_differs(idle, frame(current), tile)

        cursor.click(app)
        wait_windows(panel, 1)
        running = frame(current)
        assert pixel(running, 220, 120, WIDTH) == bytes([WINDOW]) * 3

        # Right click opens the menu: New window, one title, Unpin, Close window, Quit all.
        opened = menu(5)
        assert popup_differs(running, frame(current), tile)

        # A click on the rail outside the menu closes it and does nothing else.
        cursor.click((CENTER_X, pill_y(0)))
        line(panel.stderr, re.escape(opened) + rb"\.destroy\(\)")
        assert window_visible(current)

        # New window starts a second instance.
        menu(5)
        cursor.click((row_x, row_y(tile, 5, 0)))
        line(panel.stderr, rb"^desktop windows 2$")

        # Quit all closes every window of the app.
        menu(6)
        cursor.click((row_x, row_y(tile, 6, 5)))
        wait_windows(panel, 0)
        assert not window_visible(current)

        # Unpin rewrites the dock line; the panel reloads and the tile goes away.
        menu(4)
        cursor.click((row_x, row_y(tile, 4, 1)))
        settle(panel, b"full-redraw")
        dock = [text for text in config.read_text().splitlines() if "dock" in text]
        assert dock == ['    dock = ""'], dock
        current.finish()


def panel_rail_installed():
    """An app installed while the panel runs gets its bookmarked tile without a restart."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-installed-") as share, session("--size", SIZE, env=env) as current:
        panel, _ = start_panel(current, share, installed=False)
        settle(panel, b"full-redraw")
        before = frame(current)

        install_app(share)
        line(panel.stderr, rb"^applications reloaded$")
        settle(panel, b"full-redraw")
        assert frame(current) != before

        click(current, CENTER_X, tile_y(0, 2))
        line(panel.stderr, rb"^app \d+ rail-app")
        current.finish()


def panel_rail_urgent():
    """A window that asked for attention without focus turns its pill's dot red."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}
    danger = bytes.fromhex("ff6b5e")
    # Center of the 4 px dot inside the first pill.
    dot = (MARGIN + 16 + 40 - 10 + 2, MARGIN + 12 + 6 + 2)

    with scratch("rail-urgent-") as share, session("--size", SIZE, env=env) as current:
        panel, _ = start_panel(current, share, installed=False)
        settle(panel, b"full-redraw")

        client = current.process([HELPER, "proto-urgent"], stderr=sp.PIPE)
        line(client.stderr, rb"^urgent")

        # Workspace 2 takes focus away from the pill, so its occupied look shows.
        click(current, CENTER_X, pill_y(1))
        settle(panel, b"full-redraw")
        assert pixel(frame(current), *dot, WIDTH) == danger
        current.finish()


def panel_rail_wheel():
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-wheel-") as share, session("--size", SIZE, env=env) as current:
        panel, _ = start_panel(current, share)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)

        click(current, CENTER_X, tile)
        line(panel.stderr, rb"^app \d+ rail-app")
        settle(panel, b"redraw")
        assert window_visible(current)

        # Wheel down over the switcher goes to the next shown workspace, up comes back.
        hover(current, CENTER_X, pill_y(0))
        pointer(current, "scroll", "15")
        settle(panel, b"full-redraw")
        assert not window_visible(current)

        pointer(current, "scroll", "-15")
        settle(panel, b"full-redraw")

        # No wrap: up on the first workspace does nothing.
        pointer(current, "scroll", "-15")
        events = current.finish()
        assert events.count(["action", "workspace"]) == 2, events
