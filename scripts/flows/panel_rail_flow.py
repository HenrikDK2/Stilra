"""Rail clicks in a private headless session: launch an app, focus it, switch workspaces.

The app is a fake `.desktop` entry in a private `XDG_DATA_DIRS` that starts the flow client.
"""

import subprocess as sp
from pathlib import Path

from flow_session import BIN, HELPER, line, scratch, session
from panel_drawer_flow import click, frame, pixel

FONT = Path(__file__).resolve().parents[2] / "libs/font/tests/fixtures/NotoSans.ttf"
APP = "rail-app"
SIZE = "320x720"
WIDTH = 320
WINDOW = 57
MARGIN = 8
# Design geometry (docs/design/panel/rail.md): pills 30 px apart from y 12, then a 2 px gap,
# a separator and 13 px before the first 52 px app tile.
CENTER_X = str(MARGIN + 36)


def pill_y(row):
    return str(MARGIN + 12 + 30 * row + 12)


def tile_y(row, pills):
    return str(MARGIN + 12 + 30 * pills + 2 + 13 + 52 * row + 22)


def settle(panel, redraw):
    """Waits for the panel's repaint to reach the compositor."""
    line(panel.stderr, redraw)
    line(panel.stderr, b"panel-frame-ready")


def window_visible(current):
    return pixel(frame(current), 220, 120, WIDTH) == bytes([WINDOW]) * 3


def panel_rail_clicks():

    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with scratch("rail-share-") as share, session("--size", SIZE, env=env) as current:
        applications = share / "applications"
        applications.mkdir()
        (applications / f"{APP}.desktop").write_text(
            f"[Desktop Entry]\nName=Rail\nType=Application\nExec={HELPER} {WINDOW} --app-id {APP}\n"
        )
        config = current.path / "panel-config"
        config.write_text(f"panel {{\n    font = {FONT}\n    mono = {FONT}\n    dock = {APP}\n}}\n")
        panel = current.process(
            [BIN / "panel", "--config", config],
            env={
                "HOME": str(share / "home"),
                "XDG_DATA_HOME": str(share / "data-home"),
                "XDG_DATA_DIRS": str(share),
                "XDG_CACHE_HOME": str(current.path / "cache"),
            },
            stderr=sp.PIPE,
        )
        settle(panel, b"full-redraw")
        assert not window_visible(current)

        # A bookmarked app that is not running starts on click; its window takes focus.
        click(current, CENTER_X, tile_y(0, 2))
        line(panel.stderr, rb"^app \d+ rail-app")
        settle(panel, b"redraw")
        assert window_visible(current)

        # A middle click starts another window of the same app.
        sp_pointer = click_middle(current, CENTER_X, tile_y(0, 2))
        assert sp_pointer == 0
        line(panel.stderr, rb"^app \d+ rail-app")

        # Clicking workspace 2 leaves the window behind.
        click(current, CENTER_X, pill_y(1))
        settle(panel, b"full-redraw")
        assert not window_visible(current)

        # The running app's tile brings its window back, switching workspace.
        click(current, CENTER_X, tile_y(0, 3))
        settle(panel, b"redraw")
        assert window_visible(current)

        events = current.finish()
        assert ["action", "workspace"] in events, events


def click_middle(current, x, y):
    for action in (["move", x, y], ["button", "middle", "down"], ["button", "middle", "up"]):
        pointer = current.process([BIN / "wm-bench", "pointer", *action], stdout=sp.DEVNULL)
        status = pointer.wait()

        if status != 0:
            return status

    return 0
