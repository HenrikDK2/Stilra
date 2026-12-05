"""Rail clicks in a private headless session: launch an app, focus it, switch workspaces.

The app is a fake `.desktop` entry in a private `XDG_DATA_DIRS` that starts the flow client.
"""

import subprocess as sp
from pathlib import Path

from flow_session import BIN, HELPER, line, scratch, session
from color_tuning_flow import reconfigure
from panel_drawer_flow import click, frame, pixel
from panel_fixture import started
from panel_geometry import chevron_center, level_center

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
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
        line(panel.stderr, b"rail-reflow")
        settle(panel, b"widget-redraw")
        assert not window_visible(current)

        # The running app's tile brings its window back, switching workspace.
        click(current, CENTER_X, tile_y(0, 3))
        settle(panel, b"redraw")
        assert window_visible(current)

        events = current.finish()
        assert ["action", "workspace"] in events, events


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


def panel_rail_geometry():
    """Growing and shrinking the switcher moves two distinct app badges intact."""
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE, "WM_TEST_FREEZE_PANEL_CLOCK": "1"}

    with session("--size", SIZE, env=env) as current:
        alpha = current.client(57, "--app-id", "geometry-alpha")
        current.client(65, "--app-id", "geometry-beta")
        panel, config = geometry_panel(current)
        alias = current.path / "same-font.ttf"
        alias.symlink_to(FONT)

        def verify_full(step, font):
            incremental = frame(current)
            replacement = config.with_suffix(".new")
            replacement.write_text(f"panel {{\n font = {font}\n mono = {FONT}\n dock =\n}}\n")
            replacement.replace(config)
            settle(panel, b"full-redraw")
            assert frame(current) == incremental, (
                f"{step}: incremental and full repaint pixels differ"
            )

        geometry_step(current, panel, "Super+2", 4)
        verify_full("workspace growth", alias)
        geometry_step(current, panel, "Super+1", 3)
        verify_full("workspace shrink", FONT)
        alpha.terminate()
        alpha.wait()
        geometry_redraw(panel, 0)
        verify_full("app removal", alias)
        current.finish()


def click_middle(current, x, y):
    for action in (["move", x, y], ["button", "middle", "down"], ["button", "middle", "up"]):
        pointer = current.process([BIN / "wm-bench", "pointer", *action], stdout=sp.DEVNULL)
        status = pointer.wait()

        if status != 0:
            return status

    return 0


def panel_rail_layout():
    """A single layout hides its cell. Two layouts show a label that changes on click."""
    height = 360
    center = level_center(height, 0)

    with started(size="448x360", config="keyboard-layouts = us\n") as fixture:
        fixture.panel.wait(rb'\.keyboard_layout, \(0, Some\("us"\)\)')
        fixture.rail_ready(chevron_center(height), center)

        def label_pixels(shot):
            x, y = center

            return tuple(
                fixture.pixel(shot, col, row)
                for row in range(y - 8, y + 8)
                for col in range(x - 10, x + 10)
            )

        single = label_pixels(fixture.frame())
        reconfigure(fixture.current, "keyboard-layouts = us,de\n")
        initial = fixture.until(lambda shot: label_pixels(shot) != single)
        us = label_pixels(initial)

        fixture.pointer.click(center)
        fixture.panel.wait(rb'\.keyboard_layout, \(1, Some\("de"\)\)')
        fixture.pointer.move((400, 150))
        fixture.until(lambda shot: label_pixels(shot) not in (us, single))

        fixture.pointer.click(center)
        fixture.panel.wait(rb'\.keyboard_layout, \(0, Some\("us"\)\)')
        fixture.pointer.move((400, 150))
        fixture.until(lambda shot: label_pixels(shot) == us)

        reconfigure(fixture.current, "keyboard-layouts = us\n")
        fixture.until(lambda shot: label_pixels(shot) == single)
        events = fixture.current.finish()
        assert ["keyboard-layout", "1", "de"] in events, events
