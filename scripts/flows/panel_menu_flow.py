"""App tile tooltip, context menu, pinning and wheel steps in a private headless session."""

import os
import re
import shlex
import shutil
import subprocess as sp

from files_activation_flow import FILES_DATA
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
    rail_icon,
    rail_session,
    rail_window_count,
    settle,
    tile_y,
    wait_rail_frame,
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


def install_app(share, quiet=False, app_id=APP):
    command = shlex.join([str(HELPER), str(WINDOW), "--app-id", app_id])
    name = "Rail" if app_id == APP else app_id

    # Keep client diagnostics out of the panel's protocol event stream.
    if quiet:
        command = f'/bin/sh -c "exec {command} 2>/dev/null"'

    entry = share / f"{app_id}.desktop"
    entry.write_text(f"[Desktop Entry]\nName={name}\nType=Application\nExec={command}\n")
    entry.rename(share / "applications" / entry.name)


def start_panel(current, share, installed=True, debug=False, dock=APP):
    (share / "applications").mkdir(exist_ok=True)

    if installed:
        install_app(share, quiet=debug)

    config = current.path / "panel-config"
    config.write_text(f"panel {{\n    font = {FONT}\n    mono = {FONT}\n    dock = {dock}\n}}\n")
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


def panel_rail_tooltip():
    size = "320x360"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with scratch("rail-tip-") as share, session("--size", size, env=env) as current:
        panel, _ = start_panel(current, share, debug=True)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)
        idle = frame(current)
        Pointer(current).move((CENTER_X, tile))
        wait_popup(panel, (132, 52))
        assert popup_differs(idle, frame(current), tile)


def panel_rail_menu():
    size = "320x280"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with scratch("rail-menu-") as share, session("--size", size, env=env) as current:
        panel, _ = start_panel(current, share, debug=True)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)
        app = (CENTER_X, tile)
        row_x = BODY_X + 100
        cursor = Pointer(current)

        cursor.click(app)
        line(panel.stderr, rb"^desktop windows 1$")

        # With one window, New window starts a second instance.
        open_menu(panel, cursor, app, 5)
        cursor.click((row_x, row_y(tile, 5, 0)))
        line(panel.stderr, rb"^desktop windows 2$")

        # Quit all closes every window of the app.
        open_menu(panel, cursor, app, 6)
        cursor.click((row_x, row_y(tile, 6, 5)))
        line(panel.stderr, rb"^desktop windows 0$")


def open_menu(panel, cursor, app, rows):
    cursor.click(app, "right")

    return wait_popup(panel, (252, rows * ROW + 2 * PADDING))


def panel_rail_menu_dismiss():
    """Outside clicks dismiss the menu; Unpin removes the tile and its bookmark."""
    size = "320x280"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": size}

    with scratch("rail-dismiss-") as share, session("--size", size, env=env) as current:
        panel, config = start_panel(current, share, debug=True)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)
        app = (CENTER_X, tile)
        cursor = Pointer(current)
        # Give the rail keyboard focus before requesting the first popup grab.
        cursor.click((CENTER_X, pill_y(0)))
        opened = open_menu(panel, cursor, app, 4)

        cursor.click((CENTER_X, pill_y(0)))
        line(panel.stderr, re.escape(opened) + rb"\.destroy\(\)")

        # Unpin rewrites the dock line; the panel reloads and the tile goes away.
        open_menu(panel, cursor, app, 4)
        cursor.click((BODY_X + 100, row_y(tile, 4, 1)))
        line(panel.stderr, b"rail-layout ")
        settle(panel, b"widget-redraw")
        dock = [text for text in config.read_text().splitlines() if "dock" in text]
        assert dock == ['    dock = ""'], dock


def panel_rail_installed():
    """An app installed while the panel runs gets its bookmarked tile without a restart."""
    with scratch("rail-installed-") as share, rail_session(share) as (current, frames):
        start_panel(current, share, installed=False)
        first_pill = pill_y(0)
        before = wait_rail_frame(frames, lambda shot: rail_icon(shot, first_pill), "initial rail")
        tile = tile_y(0, 2)
        assert not rail_icon(before, tile)

        install_app(share)
        wait_rail_frame(frames, lambda shot: rail_icon(shot, tile), "installed app tile")

        click(current, CENTER_X, tile)
        wait_rail_frame(frames, lambda shot: rail_window_count(shot) == 1, "installed app window")
        current.finish()


def panel_rail_default_files():
    env = {
        "WM_PANEL_MEASURE": "1",
        "WM_BENCH_SIZE": SIZE,
        "WM_FILES_TRACE": "1",
        "PATH": f"{BIN}:{os.environ['PATH']}",
    }

    with scratch("rail-default-files-") as share, session("--size", SIZE, env=env) as current:
        (share / "applications").mkdir()
        (share / "home").mkdir()
        install_app(share, app_id="thunar")
        shutil.copyfile(FILES_DATA / "files.desktop", share / "applications/files.desktop")
        panel, _ = start_panel(current, share, installed=False, dock="@default")
        settle(panel, b"full-redraw")
        click(current, CENTER_X, tile_y(0, 2))
        line(current.app_log("files"), rb"^files-ready\b")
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
        line(panel.stderr, b"rail-layout ")
        settle(panel, b"widget-redraw")
        assert pixel(frame(current), *dot, WIDTH) == danger
        current.finish()


def panel_rail_wheel():
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-wheel-") as share, session("--size", SIZE, env=env) as current:
        panel, _ = start_panel(current, share)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)

        click(current, CENTER_X, tile)
        line(current.app_log(APP), rb"^app \d+ rail-app")
        settle(panel, b"redraw")
        assert window_visible(current)

        # Wheel down over the switcher goes to the next shown workspace, up comes back.
        hover(current, CENTER_X, pill_y(0))
        pointer(current, "scroll", "15")
        line(panel.stderr, b"rail-layout ")
        settle(panel, b"widget-redraw")
        assert not window_visible(current)

        pointer(current, "scroll", "-15")
        line(panel.stderr, b"rail-layout ")
        settle(panel, b"widget-redraw")

        # No wrap: up on the first workspace does nothing.
        pointer(current, "scroll", "-15")
        events = current.finish()
        assert events.count(["action", "workspace"]) == 2, events


def panel_rail_window_wheel():
    """Wheel over a tile cycles focus between windows of that app."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-window-wheel-") as share, session("--size", SIZE, env=env) as current:
        panel, _ = start_panel(current, share, debug=True)
        settle(panel, b"full-redraw")

        for color in (57, 91):
            current.client(color, "--app-id", APP)

        line(panel.stderr, rb"^desktop windows 2$")
        cursor = Pointer(current)
        cursor.move((CENTER_X, tile_y(0, 2)))
        request = rb"(zwlr_foreign_toplevel_handle_v1@\d+)\.activate\("
        cursor.run("scroll down 1")
        first = re.search(request, line(panel.stderr, request))[1]
        line(panel.stderr, rb"^desktop windows 2$")
        cursor.run("scroll up 1")
        second = re.search(request, line(panel.stderr, request))[1]
        assert first != second
        line(panel.stderr, rb"^desktop windows 2$")
        events = current.finish()
        focus = [event[1] for event in events if event[0] == "focus"]
        assert len(focus) >= 4 and focus[-3:] == [focus[-1], focus[-2], focus[-1]]
        assert focus[-2] != focus[-1]


def panel_rail_x11_urgent():
    """An unfocused X11 window sets the workspace urgency dot via WM_HINTS."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}
    dot = (MARGIN + 16 + 40 - 10 + 2, MARGIN + 12 + 6 + 2)

    with (
        scratch("rail-x11-urgent-") as share,
        session("--size", SIZE, "--xwayland", "on", env=env) as current,
    ):
        panel, _ = start_panel(current, share, installed=False, debug=True)
        settle(panel, b"full-redraw")
        client = current.process(
            [BIN / "wm-bench", "xsurface", str(current.wm.pid), "urgency", "0"],
            stdin=sp.PIPE,
            stdout=sp.PIPE,
        )
        line(client.stdout, rb"^enter$")
        line(panel.stderr, rb"^desktop windows 1$")
        current.send("Super+2")
        line(panel.stderr, b"rail-layout ")
        settle(panel, b"widget-redraw")
        assert pixel(frame(current), *dot, WIDTH) != bytes.fromhex("ff6b5e")
        client.stdin.write(b"start\n")
        client.stdin.flush()
        line(panel.stderr, rb"wm_panel_v1@\d+\.urgent,")
        settle(panel, b"widget-redraw")
        assert pixel(frame(current), *dot, WIDTH) == bytes.fromhex("ff6b5e")
