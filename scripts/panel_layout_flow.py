"""Panel rail layout at small and large outputs: dock icons stay inside their tiles.

No icon theme is installed, so each default dock app draws its built-in art, which fills
the icon square exactly. The rail sits at the output's 8 px margin.
"""

import subprocess as sp
from pathlib import Path

from flow_session import BIN, session
from frame_pixels import Frame
from session_io import dump_frame

FONT = Path(__file__).resolve().parents[1] / "libs/font/tests/fixtures/NotoSans.ttf"
CONFIG = f"panel {{\n    font = {FONT}\n    mono = {FONT}\n}}\n"
MARGIN = 8
# Design geometry inside the rail (docs/design/panel/README.md).
TILE_X, TILE_SIZE, DOCK_TOP, TILE_PITCH = 14, 44, 227, 52
ICON_INSET = (TILE_SIZE - 32) // 2
LAUNCHER_HEIGHT = 32


def first_paint(current):
    """Starts the panel and returns once wm has taken its first buffer."""
    share = current.path / "share"
    env = {
        "HOME": str(share / "home"),
        "XDG_DATA_HOME": str(share / "data-home"),
        "XDG_DATA_DIRS": str(share),
        "XDG_CACHE_HOME": str(current.path / "cache"),
        "WAYLAND_DEBUG": "1",
    }
    config = current.path / "panel-config"
    config.write_text(CONFIG)
    panel = current.process([BIN / "panel", "--config", config], env=env, stderr=sp.PIPE)

    for record in panel.stderr:
        if b"wl_buffer" in record and b".release" in record:
            return

    raise AssertionError("panel exited before its first frame")


def tile_top(index):
    return MARGIN + DOCK_TOP + index * TILE_PITCH


def extent(values, background):
    """First and last index whose pixel differs from `background`, or None."""
    marked = [i for i, value in enumerate(values) if value != background]

    return (marked[0], marked[-1]) if marked else None


def assert_icon_inside(frame, index):
    """The icon fills the tile's centered inner square and nothing reaches the tile edge."""
    left = MARGIN + TILE_X
    top = tile_top(index)
    middle = TILE_SIZE // 2
    tile = frame.pixel(left + 2, top + middle)
    # The middle row and column avoid the tile's rounded corners.
    row = [frame.pixel(left + x, top + middle) for x in range(TILE_SIZE)]
    column = [frame.pixel(left + middle, top + y) for y in range(TILE_SIZE)]
    horizontal = extent(row, tile)
    vertical = extent(column, tile)
    inner = (ICON_INSET, TILE_SIZE - ICON_INSET - 1)

    assert horizontal == inner, (index, horizontal, inner)
    assert vertical == inner, (index, vertical, inner)


def assert_glass(frame, top, bottom):
    """Rows `top..bottom` hold only rail glass between the tile columns."""
    for y in range(top, bottom):
        glass = frame.pixel(MARGIN + 4, y)
        row = [
            frame.pixel(x, y) for x in range(MARGIN + TILE_X - 2, MARGIN + TILE_X + TILE_SIZE + 2)
        ]
        assert set(row) == {glass}, (y, set(row), glass)


def layout(size, shown):
    width, height = size

    with session("--size", f"{width}x{height}") as current:
        first_paint(current)
        frame = Frame.parse(dump_frame(current.fd, current.path / "frame"))

        for index in range(shown):
            assert_icon_inside(frame, index)
            # The gap below each tile stays empty: no icon spills out.
            assert_glass(frame, tile_top(index) + TILE_SIZE + 1, tile_top(index) + TILE_PITCH - 1)

        # The shown tiles and the launcher below them, then glass: tiles that do not fit
        # are hidden, never squeezed.
        launcher_bottom = tile_top(shown) + LAUNCHER_HEIGHT
        edge = MARGIN + TILE_X + 2
        column = range(tile_top(0) - 4, launcher_bottom + 20)
        blocks = runs([frame.pixel(edge, y) != frame.pixel(MARGIN + 4, y) for y in column])
        assert blocks == shown + 1, (blocks, shown)
        current.finish()


def runs(flags):
    """Number of runs of consecutive true values."""
    return sum(1 for i, flag in enumerate(flags) if flag and (i == 0 or not flags[i - 1]))


def small():
    # 584 px of rail: three of the seven default tiles fit above the status group.
    layout((800, 600), 3)


def large():
    layout((1920, 1080), 7)
