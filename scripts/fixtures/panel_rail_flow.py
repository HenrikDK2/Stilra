"""Rail clicks in a private headless session: launch an app, focus it, switch workspaces.

The app is a fake `.desktop` entry in a private `XDG_DATA_DIRS` that starts the flow client.
"""

import subprocess as sp
from pathlib import Path

from flow_session import BIN, line

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
APP = "rail-app"
SIZE = "320x720"
WIDTH = 320
WINDOW = 57
MARGIN = 8
# Design geometry (docs/design/panel/rail.md): pills 30 px apart from y 12, then a 2 px gap,
# a separator and 13 px before the first 52 px app tile.
CENTER_X = str(MARGIN + 36)


def settle(panel, redraw):
    """Waits for the panel's repaint to reach the compositor."""
    line(panel.stderr, redraw)
    line(panel.stderr, b"panel-frame-ready")


def geometry_panel(current, font=FONT):
    """Starts a measured rail with deterministic fonts and fallback app badges."""
    config = current.path / "geometry-panel"
    config.write_text(f"panel {{\n font = {font}\n mono = {FONT}\n dock =\n}}\n")
    panel = current.process(
        [BIN / "panel", "--config", config],
        env={"XDG_DATA_HOME": str(current.path), "XDG_DATA_DIRS": str(current.path)},
        stderr=sp.PIPE,
    )
    settle(panel, b"full-redraw")

    return panel, config


def geometry_step(current, panel, key, expected):
    current.send(key)
    return geometry_redraw(panel, expected)


def geometry_redraw(panel, expected):
    layout = line(panel.stderr, rb"^(rail-layout|full-redraw) ")
    assert layout.startswith(b"rail-layout "), layout
    moved = line(panel.stderr, rb"^rail-reflow ")
    assert int(moved.split()[1]) >= 44, moved
    redraw = line(panel.stderr, rb"^(widget|full)-redraw ")
    assert redraw.split()[:2] == [b"widget-redraw", str(expected).encode()], redraw
    line(panel.stderr, b"panel-frame-ready")

    return int(layout.split()[1]) + int(redraw.split()[2])
