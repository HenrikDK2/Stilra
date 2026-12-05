"""Nested input capture (a click captures host input, Right Ctrl releases it) and launcher."""

from pathlib import Path
import subprocess as sp
import sys

from flow_session import scratch
from frame_pixels import Frame
from pointer_flows import NESTED_FLOAT, pointer_stream
from session_io import recorded_frames

FLOAT = NESTED_FLOAT


def nested(session, line, BIN, HELPER, BG):
    with session(config=NESTED_FLOAT) as host:
        child = host.process(
            [
                BIN / "wm",
                "--backend",
                "nested",
                "--mod",
                "alt",
                "--socket",
                "inner",
                "--size",
                "200x120",
                "--trace",
                host.path / "nested.trace",
            ],
            stdout=sp.PIPE,
        )
        assert child.stdout.readline() == b"inner\n"
        window = host.process(["env", "WAYLAND_DISPLAY=inner", HELPER, "95"], stderr=sp.PIPE)
        line(window.stderr, b"frame done")
        host.pixels((16, 16, BG), (76, 76, 95))
        injector = host.process([HELPER, "0", "pointer"], stderr=sp.PIPE)
        assert injector.wait() == 0
        line(window.stderr, b"motion 16 16")
        line(window.stderr, b"button 272")
        host.send("a")
        line(window.stderr, b"key 30")
        host.send("Alt+Shift+E")
        assert child.wait() == 0
        assert " present " in (host.path / "nested.trace").read_text()
        host.finish()

    for pool in ("sealed-pool", "plain-pool"):
        with session(config=NESTED_FLOAT) as host:
            child = host.process(
                [
                    BIN / "wm",
                    "--backend",
                    "nested",
                    "--mod",
                    "alt",
                    "--socket",
                    "inner",
                    "--size",
                    "320x240",
                    "--trace",
                    host.path / "nested.trace",
                ],
                stdout=sp.PIPE,
            )
            assert child.stdout.readline() == b"inner\n"
            window = host.process(
                [
                    "env",
                    "WAYLAND_DISPLAY=inner",
                    HELPER,
                    "95",
                    "fullscreen-initial",
                    pool,
                ],
                stderr=sp.PIPE,
            )
            line(window.stderr, b"frame done")
            host.pixels((160, 120, 95))
            host.send("Alt+Shift+E")
            assert child.wait() == 0
            direct = "present path=direct" in (host.path / "nested.trace").read_text()
            assert direct == (pool == "sealed-pool"), pool
            host.finish()


# The nested window is 200x120, centered on the 320x240 host output at (60, 60).
WINDOW_POINT = (76, 76)


def start_nested(host, line, BIN, HELPER, *extra, client_args=("95",)):
    """Start a nested wm inside `host` with one client window; return both processes."""
    child = host.process(
        [
            BIN / "wm",
            "--backend",
            "nested",
            "--socket",
            "inner",
            "--trace",
            host.path / "nested.trace",
            *extra,
        ],
        # Both wms would write the host's recorded frames to the same files.
        env={"WM_TEST_ANIMATION_FRAMES": None},
        stdout=sp.PIPE,
        stderr=sp.PIPE,
    )
    assert child.stdout.readline() == b"inner\n"
    window = host.process(
        [HELPER, *client_args],
        env={"WAYLAND_DISPLAY": "inner"},
        stdin=sp.PIPE,
        stderr=sp.PIPE,
    )
    line(window.stderr, b"frame done")

    return child, window


def click(pointer, x, y):
    pointer("move", x, y)
    pointer("button", "left", "down")
    pointer("button", "left", "up")


def capture(session, line, BIN, HELPER):
    """A click captures: the host pointer stays locked and Super reaches the nested wm."""
    with session(config=FLOAT) as host:
        child, window = start_nested(host, line, BIN, HELPER, "--size", "200x120")
        pointer = pointer_stream(host, line, BIN)
        click(pointer, *WINDOW_POINT)
        line(child.stderr, b"input captured; Right Ctrl releases")
        line(window.stderr, b"button 272")

        # Locked: the host pointer stays put, and the motion delta (224, 0) moves only
        # the nested cursor, clamped to the nested output's right edge at (199, 16).
        # Unlocked, the host pointer would leave the window. The client sits at (2, 2).
        pointer("move", 300, WINDOW_POINT[1])
        line(window.stderr, b"motion 197 14")

        # The host passes its own exit shortcut to the nested wm.
        host.send("Super+Shift+E")
        assert child.wait() == 0
        host.finish()


def release(session, line, BIN, HELPER):
    """Right Ctrl releases the capture; Super then goes to the host until the next click."""
    with session(config=FLOAT) as host:
        child, _ = start_nested(host, line, BIN, HELPER, "--size", "200x120")
        pointer = pointer_stream(host, line, BIN)
        click(pointer, *WINDOW_POINT)
        line(child.stderr, b"input captured")
        host.send("right-ctrl")
        line(child.stderr, b"input released")
        host.send("Super+Tab")

        click(pointer, *WINDOW_POINT)
        line(child.stderr, b"input captured")
        host.send("Super+Shift+E")
        assert child.wait() == 0
        trace = host.finish()

        assert ["action", "layout_next"] in trace
        nested = (host.path / "nested.trace").read_text()
        assert " action layout_next" not in nested
        # The host key press and release never reach the nested wm.
        assert " key_in 97:" not in nested


def cursor_at(frame, x, y):
    """The arrow tip (black) at host pixel (x, y) with its white fill below the tip."""
    return frame.pixel(x, y) == (0, 0, 0) and frame.pixel(x + 1, y + 4) == (255, 255, 255)


def cursor(session, line, BIN, HELPER):
    """Captured: the host cursor is hidden and the nested wm draws its own, moved by
    relative motion. Release: the cursor hint goes to the host and its cursor returns."""
    with scratch("wm-frames-") as frames_dir:
        env = {"WM_TEST_ANIMATION_FRAMES": str(frames_dir)}

        with session(config=FLOAT, env=env) as host:
            frames = recorded_frames(frames_dir)
            child, window = start_nested(host, line, BIN, HELPER, "--size", "200x120")
            pointer = pointer_stream(host, line, BIN)
            click(pointer, *WINDOW_POINT)
            line(child.stderr, b"input captured")

            # The nested cursor appears where the click happened: nested (16, 16).
            for ppm in frames:
                if cursor_at(Frame.parse(ppm), *WINDOW_POINT):
                    break

            # The locked host pointer stays; relative motion (20, 0) moves the nested
            # cursor to (36, 16) and the old sprite is gone.
            pointer("move", WINDOW_POINT[0] + 20, WINDOW_POINT[1])
            line(window.stderr, b"motion 34 14")
            moved = (WINDOW_POINT[0] + 20, WINDOW_POINT[1])

            for ppm in frames:
                frame = Frame.parse(ppm)

                if cursor_at(frame, *moved):
                    assert frame.pixel(*WINDOW_POINT) == (95, 95, 95), frame.pixel(*WINDOW_POINT)
                    break

            # Release shows the host cursor again and the nested one disappears.
            host.send("right-ctrl")
            line(child.stderr, b"input released")

            for ppm in frames:
                if Frame.parse(ppm).pixel(*moved) == (95, 95, 95):
                    break

            # The next capture's lock request follows the shape restore on the same
            # connection, so the host has seen both when the capture is active.
            click(pointer, *WINDOW_POINT)
            line(child.stderr, b"input captured")
            host.send("Super+Shift+E")
            assert child.wait() == 0
            trace = host.finish()

    rows = [row for row in trace if row[0] in ("pointer-cursor", "pointer-hint")]
    # The shape the host window gets on entry, then capture, then release.
    assert rows[:4] == [
        ["pointer-cursor", "shape"],
        ["pointer-cursor", "hidden"],
        ["pointer-hint", "36", "16"],
        ["pointer-cursor", "shape"],
    ], rows


def fallback(session, line, BIN, HELPER):
    """Without shortcut inhibit on the host, Mod is Alt and the window takes 80% of the host."""
    with session(config=FLOAT, env={"WM_TEST_NO_SHORTCUTS_INHIBIT": "1"}) as host:
        child, _ = start_nested(host, line, BIN, HELPER)
        line(child.stderr, b"host lacks keyboard shortcut inhibit; Mod is Alt")
        # A 256x192 window centered on the 320x240 host spans (32, 24) to (287, 215);
        # the default 200x120 would end at (259, 179).
        host.pixels((40, 32, 95), (276, 204, 95))
        host.send("Alt+Shift+E")
        assert child.wait() == 0
        host.finish()


def rotated(session, line, BIN, HELPER):
    """A rotated nested output presents its displayed pixels upright to the host."""
    with session() as host:
        config = host.path / "inner.config"
        config.write_text("output WM-1 {\n transform = 90\n}\n")
        child, patch = start_nested(
            host,
            line,
            BIN,
            HELPER,
            "--size",
            "240x320",
            "--config",
            config,
            client_args=("95", "patch"),
        )
        line(patch.stderr, b"background ready")
        patch.stdin.write(b"48 36 96 72 200\n")
        patch.stdin.flush()
        line(patch.stderr, b"patch shown")
        host.pixels((72, 96, 200), (32, 120, 95), (223, 72, 95))
        child.terminate()
        assert child.wait() == 0
        host.finish()


def desktop(session, line, BIN, HELPER):
    """`scripts/dev/desktop` runs wm nested in a fresh runtime dir and removes it on exit."""
    script = Path(__file__).resolve().parents[1] / "dev/desktop"

    with session(config=FLOAT) as host:
        pointer = pointer_stream(host, line, BIN)

        for bus in ([], ["--private-bus"]):
            child = host.process(
                [sys.executable, script, "--wm", BIN / "wm", "--size", "200x120", *bus],
                stdout=sp.PIPE,
                stderr=sp.PIPE,
            )
            name = child.stdout.readline().decode().strip()
            (runtime,) = host.path.glob("stilra-nested-*")
            assert (runtime / name).is_socket(), (bus, name)

            click(pointer, *WINDOW_POINT)
            line(child.stderr, b"input captured")
            host.send("Super+Shift+E")
            assert child.wait() == 0, bus
            assert not list(host.path.glob("stilra-nested-*")), bus

        host.finish()


def layer_width(line, layer):
    """Width of the next `layer buffer WxH` line: the layer surface spans the output."""
    text = line(layer.stderr, rb"^layer buffer \d+x20")

    return int(text.split()[2].split(b"x")[0])


def resize(session, line, BIN, HELPER):
    """The host resizes the nested window: the output follows and a layer surface
    (panel, wallpaper) gets the new width, smaller then larger again."""
    with session() as host:
        child, _ = start_nested(host, line, BIN, HELPER)
        layer = host.process(
            ["env", "WAYLAND_DISPLAY=inner", HELPER, "scale-layer"], stderr=sp.PIPE
        )
        full = layer_width(line, layer)

        # A second host window halves the nested window's tile.
        other = host.client(40)
        half = layer_width(line, layer)
        assert half < full, (half, full)

        # Closing it gives the tile, and the nested output, back.
        other.terminate()
        assert layer_width(line, layer) == full

        child.terminate()
        assert child.wait() == 0
        host.finish()
        nested = (host.path / "nested.trace").read_text()

    assert f"output-size {half}x" in nested


def rescale(session, line, BIN, HELPER):
    """Follow a live host scale change and retain an explicit inner scale on reload."""
    host_output = "output {\n scale = {}\n}\n"

    with session("--size", "960x640", config=FLOAT + host_output.replace("{}", "1.5")) as host:
        config = host.path / "inner.config"
        config.write_text("")
        child, _ = start_nested(host, line, BIN, HELPER, "--size", "400x220", "--config", config)
        client = host.process(
            ["env", "WAYLAND_DISPLAY=inner", HELPER, "scale-fractional"], stderr=sp.PIPE
        )
        line(client.stderr, rb"^fractional buffer .* scale 180$")
        (host.path / "config/stilra/config").write_text(FLOAT + host_output.replace("{}", "2"))
        line(client.stderr, rb"^fractional buffer .* scale 240$")
        config.write_text(host_output.replace("{}", "1.25"))
        line(client.stderr, rb"^fractional buffer .* scale 150$")
        child.terminate()
        assert child.wait() == 0
        trace = [
            row.split(maxsplit=1)[1]
            for row in (host.path / "nested.trace").read_text().splitlines()
            if " output-" in row
        ]
        assert "output-size 600x330 logical 400x220" in trace, trace
        # Host reload also reconfigures its float. Use that new logical size.
        last_size = next(row for row in reversed(trace) if row.startswith("output-size "))
        _, physical, _, logical = last_size.split()
        width, height = map(int, logical.split("x"))
        assert physical == f"{width * 2}x{height * 2}", trace
        assert f"output-scale 1.25@{round(width * 2 / 1.25)}x{round(height * 2 / 1.25)}" in trace
        host.finish()
