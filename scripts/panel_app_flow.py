"""Panel redraws and usable-area integration in private headless sessions."""

import re
import signal
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from flow_session import BIN, line, session
from layout_flow import FOCUS
from session_io import dump_frame


def config(color):
    font = Path(__file__).resolve().parents[1] / "crates/shared/font/tests/fixtures/NotoSans.ttf"
    return f"""panel {{
    font = {font}
    mono = {font}
    theme = light
    dock = flow-client
}}
theme {{
    ws-active = #{color}
    hover = #6fc512
    focus = #ef148b
}}
"""


def panel_rail():
    with session("--size", "320x720", env={"WM_BENCH_SIZE": "320x720"}) as current:
        # Keep the manually launched panel independent of wm's child supervision.
        path = current.path / "panel-config"
        path.write_text(config("2367ba"))
        current.env["XDG_CACHE_HOME"] = str(current.path / "cache")
        process = current.process(
            ["env", "WAYLAND_DEBUG=1", BIN / "panel", "--config", path],
            stderr=subprocess.PIPE,
        )
        log = []

        def wait_paint(expected):
            matching = False

            for record in process.stderr:
                log.append(record)

                if expected.search(record):
                    matching = True

                if matching and b"wl_buffer" in record and b".release" in record:
                    return

            raise AssertionError(b"".join(log[-10:]))

        def check_cell(color):
            frame = dump_frame(current.fd, current.path / "frame")
            pixels = frame.split(b"\n255\n", 1)[1]
            # Inside the active cell with either compositor margin policy.
            offset = 3 * (320 * 62 + 24)
            actual = pixels[offset : offset + 3]
            assert actual == bytes.fromhex(color), (color, actual.hex())

        full = re.compile(rb"wl_surface.*\.damage\(0, 0, 72,")
        wait_paint(full)
        check_cell("2367ba")

        replacement = path.with_suffix(".new")
        replacement.write_text(config("e86735"))
        replacement.replace(path)
        cell = re.compile(rb"wl_surface.*\.damage\(3, 44, 34, 34\)")
        wait_paint(cell)
        check_cell("e86735")

        # Invalid override falls back to the configured light palette.
        path.write_text(config("invalid"))
        wait_paint(cell)
        check_cell("e8930c")
        assert any(b"invalid setting" in record and b"ws-active" in record for record in log)

        pointer = current.process(
            [BIN / "wm-bench", "pointer", "move", "24", "62"],
            stdout=subprocess.DEVNULL,
        )
        assert pointer.wait() == 0
        wait_paint(cell)
        check_cell("6fc512")

        for action in ("down", "up"):
            clicked = current.process(
                [BIN / "wm-bench", "pointer", "button", "left", action],
                stdout=subprocess.DEVNULL,
            )
            assert clicked.wait() == 0

        current.send("Tab")
        wait_paint(re.compile(rb"wl_surface.*\.damage\(3, 8, 66, 34\)"))
        pixels = dump_frame(current.fd, current.path / "frame").split(b"\n255\n", 1)[1]
        # Center of the mode focus ring, accounting for optional compositor margins.
        focus_samples = [3 * (320 * y + x) for x, y in ((36, 8), (44, 16))]
        assert any(pixels[offset : offset + 3].hex() == "ef148b" for offset in focus_samples)
        check_cell("6fc512")

        process.send_signal(signal.SIGTERM)
        _, tail = process.communicate()
        assert process.returncode == 0
        wire = b"".join(log) + tail
        damage = re.findall(rb"\.damage\((\d+), (\d+),", wire)
        # Only the minute clock may submit another buffer between barriers.
        assert sum(int(top) < 600 for _, top in damage) == 5, damage
        assert all(b".damage(" in batch for batch in wire.split(b".attach(")[:-1])
        assert b".frame(" not in wire
        current.finish()


def panel_arrangement():
    with TemporaryDirectory() as cache:
        env = {"WAYLAND_DEBUG": "client", "XDG_CACHE_HOME": cache}

        with session(config=config("2367ba"), env=env) as current:
            line(current.wm.stderr, rb"wl_buffer.*release")
            current.env.pop("WAYLAND_DEBUG")
            window = current.client(57)
            # 72 px exclusive zone plus 8 px margin, then 2 px window border.
            current.pixels((80, 120, FOCUS), (82, 120, 57), (319, 120, FOCUS))
            assert window.poll() is None
            current.finish()
