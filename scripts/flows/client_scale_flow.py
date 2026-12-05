"""Panel and wallpaper at fractional and integer output scales: the buffer is the physical
size, the viewport destination is the logical size, and clicks still land on logical widgets."""

import re
import subprocess as sp
from pathlib import Path

from flow_session import BIN, line, session
from frame_pixels import Frame
from panel_drawer_flow import click, frame, hover, pixel
from panel_rail_flow import settle

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
SIZE = "320x720"
WIDTH = 320
MARGIN = 8
RAIL_LOGICAL_WIDTH = 72
ACTIVE = "2367ba"
SCALES = (("1.25", 125), ("2", 200))

BUFFER = re.compile(rb"wl_shm_pool@\d+\.create_buffer\(wl_buffer@\d+, \d+, (\d+), (\d+), (\d+), ")
DESTINATION = re.compile(rb"wp_viewport@\d+\.set_destination\((\d+), (\d+)\)")


def physical(logical, hundredths):
    """Protocol rounding: half up."""
    return (logical * hundredths + 50) // 100


def read_size(stream, pattern):
    """First `(width, height)` the debug log of `stream` shows for `pattern`."""
    match = pattern.search(line(stream, pattern.pattern))

    return int(match.group(1)), int(match.group(2))


def panel_at(name, hundredths):
    config = f"output {{\n scale = {name}\n}}\n"
    env = {"WM_PANEL_MEASURE": "1", "WM_BENCH_SIZE": SIZE}

    with session("--size", SIZE, config=config, env=env) as current:
        path = current.path / "panel-config"
        path.write_text(
            f"panel {{\n    font = {FONT}\n    mono = {FONT}\n    theme = light\n}}\n"
            f"theme {{\n    ws-active = #{ACTIVE}\n}}\n"
        )
        current.env["XDG_CACHE_HOME"] = str(current.path / "cache")
        panel = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path],
            stderr=sp.PIPE,
        )

        buffer = read_size(panel.stderr, BUFFER)
        destination = read_size(panel.stderr, DESTINATION)
        assert destination[0] == RAIL_LOGICAL_WIDTH, destination
        assert buffer == tuple(physical(side, hundredths) for side in destination), (
            buffer,
            destination,
        )

        settle(panel, b"full-redraw")
        shown = frame(current)

        # The pill edge is one pixel wide: no blur from resampling an integer-scale buffer.
        row = physical(MARGIN + 12 + 4, hundredths)
        edge = {pixel(shown, x, row, WIDTH) for x in range(WIDTH)}
        assert bytes.fromhex(ACTIVE) in edge, edge

        # A click at the physical position of workspace pill 2 still hits it.
        position = (
            str(physical(MARGIN + 36, hundredths)),
            str(physical(MARGIN + 12 + 30 + 12, hundredths)),
        )
        hover(current, *position)
        settle(panel, b"widget-redraw")
        click(current, *position)
        settle(panel, b"widget-redraw")
        trace = current.finish()

    assert ["action", "workspace"] in trace, trace


def wallpaper_at(name, hundredths):
    config = f"output {{\n scale = {name}\n}}\n"
    red, blue, background = b"\xff\0\0", b"\0\0\xff", bytes.fromhex("010203")

    with session("--size", "320x240", config=config) as current:
        image = current.path / "edge.ppm"
        image.write_bytes(Frame(2, 1, red + blue).ppm())
        process = current.process(
            [
                BIN / "wallpaper",
                *("-i", image, "-m", "center", "-c", "#010203"),
            ],
            env={
                "WAYLAND_DEBUG": "1",
                "WM_WALLPAPER_MEASURE": "1",
                "XDG_CONFIG_HOME": str(current.path / "wallpaper-config"),
            },
            stderr=sp.PIPE,
        )

        buffer = read_size(process.stderr, BUFFER)
        destination = read_size(process.stderr, DESTINATION)
        assert buffer == (320, 240), buffer
        assert buffer == tuple(physical(side, hundredths) for side in destination), (
            buffer,
            destination,
        )

        # A callback on the buffer commit confirms the compositor processed it.
        line(process.stderr, rb"^wallpaper-frame-ready$")

        # The two-pixel image lands 1:1 in physical pixels: a hard edge, no blur.
        current.pixels(
            (158, 119, background),
            (159, 119, red),
            (160, 119, blue),
            (161, 119, background),
        )
        current.finish()


def named_flows():
    flows = {}

    for name, hundredths in SCALES:
        flows[f"client-scale-panel-{name}"] = lambda n=name, h=hundredths: panel_at(n, h)
        flows[f"client-scale-wallpaper-{name}"] = lambda n=name, h=hundredths: wallpaper_at(n, h)

    return flows
