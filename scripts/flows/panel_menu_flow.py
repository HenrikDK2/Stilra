"""App tile tooltip, context menu, pinning and wheel steps in a private headless session."""

import subprocess as sp

from flow_session import BIN, line, scratch, session
from panel_drawer_flow import click, frame, hover, pixel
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


def right_click(current, x, y):
    pointer(current, "move", x, y)
    pointer(current, "button", "right", "down")
    pointer(current, "button", "right", "up")


def row_y(tile, rows, row):
    """Screen y of the center of menu row `row` for a tile centered at `tile`."""
    top = int(tile) - (rows * ROW + 2 * PADDING) // 2

    return str(top + PADDING + row * ROW + ROW // 2)


def wait_windows(current, panel, count):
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


def install_app(share):
    (share / "applications" / f"{APP}.desktop").write_text(
        f"[Desktop Entry]\nName=Rail\nType=Application\nExec={HELPER} {WINDOW} --app-id {APP}\n"
    )


def start_panel(current, share, installed=True):
    (share / "applications").mkdir()

    if installed:
        install_app(share)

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
        },
        stderr=sp.PIPE,
    )

    return panel, config


def panel_rail_menu():
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-menu-") as share, session("--size", SIZE, env=env) as current:
        panel, config = start_panel(current, share)
        settle(panel, b"full-redraw")
        tile = tile_y(0, 2)
        row_x = str(BODY_X + 100)
        idle = frame(current)

        def move_wait(x, y):
            """Moves the pointer and waits for the popup it opens (tooltip or preview)."""
            hover(current, x, y)
            line(panel.stderr, rb"popup-frame-ready")

        # Hovering a tile shows its tooltip after a delay.
        move_wait(CENTER_X, tile)
        assert popup_differs(idle, frame(current), tile)
        move_wait(CENTER_X, pill_y(0))
        move_wait(CENTER_X, tile)

        pointer(current, "button", "left", "down")
        pointer(current, "button", "left", "up")
        line(panel.stderr, rb"^app \d+ rail-app")
        wait_windows(current, panel, 1)
        assert window_visible(current)
        running = frame(current)

        # Right click opens the menu: New window, one title, Unpin, Close window, Quit all.
        right_click(current, CENTER_X, tile)
        line(panel.stderr, rb"popup-frame-ready")
        assert popup_differs(running, frame(current), tile)

        # A click on the rail outside the menu closes it and does nothing else.
        click(current, CENTER_X, pill_y(0))
        assert window_visible(current)

        # New window starts a second instance.
        move_wait(CENTER_X, tile)
        right_click(current, CENTER_X, tile)
        line(panel.stderr, rb"popup-frame-ready")
        click(current, row_x, row_y(tile, 5, 0))
        line(panel.stderr, rb"^app \d+ rail-app")

        # Quit all closes every window of the app.
        move_wait(CENTER_X, tile)
        right_click(current, CENTER_X, tile)
        line(panel.stderr, rb"popup-frame-ready")
        click(current, row_x, row_y(tile, 6, 5))
        wait_windows(current, panel, 0)
        assert not window_visible(current)

        # Unpin rewrites the dock line; the panel reloads and the tile goes away.
        move_wait(CENTER_X, tile)
        right_click(current, CENTER_X, tile)
        line(panel.stderr, rb"popup-frame-ready")
        click(current, row_x, row_y(tile, 4, 1))
        settle(panel, b"full-redraw")
        dock = [text for text in config.read_text().splitlines() if "dock" in text]
        assert dock == ["    dock ="], dock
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
