"""Measure edge spread and verify window effects in private compositor sessions."""

import math
import subprocess as sp
from pathlib import Path
from statistics import mean, pvariance

from capture_flow import Capture
from frame_pixels import Frame
from wallpaper_flow import launch


def write_edge_wallpaper(path):
    """A 320x1 wallpaper: black left half, white right half."""
    edge = Frame.solid(320, 1, 0)
    edge.fill(160, 0, 160, 1, 255)
    path.write_bytes(edge.ppm())


def cache_flow(session, binary, line):
    with session(config="app tool {\n floating = yes\n opacity = 0%\n blur = 12\n}\n") as s:
        bg = s.process(
            [binary.parent / "examples/flow-client", "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE
        )
        line(bg.stderr, b"background ready")

        def patch(x, y, w, h, value):
            bg.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")

        patch(160, 0, 160, 240, 255)
        before = s.frame()
        s.client(80, "float", "tool")
        after = s.frame()

        for y in range(240):
            intervals = [(0, 118), (202, 320)] if 88 <= y < 152 else [(0, 320)]

            for left, right in intervals:
                assert after.crop(left, y, right - left, 1) == before.crop(left, y, right - left, 1)

        assert 12 < after.pixel(159, 120)[0] < 242

        def pointer(*args):
            sp.run(
                [binary.parent / "wm-bench", "pointer", *map(str, args)],
                env=s.env,
                stdout=sp.DEVNULL,
                check=True,
            )

        pointer("drag", "left", 140, 120)
        pointer("move", 205, 120)
        s.pixels((240, 120, 255))
        pointer("move", 140, 120)
        pointer("button", "left", "up")
        assert after == s.frame()
        patch(313, 220, 1, 1, 65)
        s.frame((313, 220, 65))
        patch(181, 91, 5, 4, 0)
        final = s.frame()
        assert final.pixel(183, 93)[0] < after.pixel(183, 93)[0]
        counts = [int(n) for e, n in s.finish() if e == "blur-tiles"]
        assert counts == [6, 1], counts


def prewarm_flow(session, binary, line):
    size = 1024
    config = "app tool {\n floating = yes\n opacity = 0%\n blur = 24\n}\n"

    with session("--size", f"{size}x{size}", env={"WM_BENCH_COMPOSE": "1"}, config=config) as s:
        image = Frame.solid(8, 8, 180)
        image.fill(0, 0, 1, 1, 40)
        wallpaper = s.path / "prewarm.ppm"
        wallpaper.write_bytes(image.ppm())
        launch(s, binary, line, "-i", str(wallpaper), "-m", "stretch")

        capture = Capture(s, size=f"{size} {size}")
        capture.request()
        capture.frame()
        capture.request()
        s.client(80, "float", "tool")
        _, pixels = capture.frame()
        center = (size // 2 * size + size // 2) * 3

        # Capture each damage frame until the desktop replaces the fallback.
        while pixels[center : center + 3] == bytes((21, 24, 30)):
            capture.request()
            _, pixels = capture.frame()

        observed = tuple(pixels[center : center + 3])
        capture.stop()

        events = s.finish()
        assert observed == (180, 180, 180), (observed, events[-35:])
        names = [event[0] for event in events]
        start = names.index("blur-prewarm-pending")
        end = names.index("blur-prewarm-ns")
        compose = [int(event[1]) for event in events[start:end] if event[0] == "compose-ns"]
        assert compose and max(compose) <= 8_333_333, compose

    live_prewarm(session, binary, line, config)


def live_prewarm(session, binary, line, config):
    config += "output WM-1 {\n scale = 4\n}\n"
    width, height = 1280, 960

    with session("--size", f"{width}x{height}", "--renderer", "software", config=config) as s:
        bg = s.process(
            [binary.parent / "examples/flow-client", "30", "patch"], stdin=sp.PIPE, stderr=sp.PIPE
        )
        line(bg.stderr, b"background ready")

        def patch(x, width, value):
            bg.stdin.write(f"{x} 0 {width} 240 {value}\n".encode())
            bg.stdin.flush()
            line(bg.stderr, b"patch shown")

        s.client(80, "float", "tool")
        capture = Capture(s, size=f"{width} {height}")
        edge = (480 * width + 636) * 3

        def wait_for_pixel(gray):
            expected = bytes((gray,) * 3)

            # Every request waits for the next damage-driven capture.
            while True:
                capture.request()
                _, pixels = capture.frame()

                if pixels[edge : edge + 3] == expected:
                    return

        wait_for_pixel(30)
        patch(0, 320, 60)
        patch(160, 160, 220)
        wait_for_pixel(120)
        capture.stop()

        events = s.finish()
        builds = [event for event in events if event[0] == "blur-prewarm-ns"]
        assert len(builds) >= 2, events[-35:]


def alpha_flow(session, binary, line):
    rules = "window {\n opacity = 0%\n frost = 100%\n}\napp org.* {\n opacity = 100%\n blur = 20\n}\napp org.glass {\n frost = 0%\n}\n"

    with session(config=rules) as s:
        image = s.path / "edge.ppm"
        write_edge_wallpaper(image)
        launch(s, binary, line, "-i", str(image), "-m", "stretch")
        s.client(61, "glass-alpha", "org.glass")
        data = s.frame((163, 120, 61), (300, 120, 61), (15, 120, 0))
        assert 50 < data.pixel(159, 120)[0] < 180
        assert data.pixel(48, 120) == (32, 24, 16)
        path = Path(s.env["XDG_CONFIG_HOME"]) / "stilra/config"
        path.write_text("window {\n opacity = 75%\n blur = 20\n frost = 100%\n}\n")
        line(s.wm.stderr, b"^config ok$")
        frame = s.frame()

        # The unblurred source is black here. Frost is neutral gray with one
        # shared noise sample across channels, weighted by 1 - .75 * 128/255.
        for value, source in zip(frame.pixel(48, 120), (32, 24, 16)):
            assert abs(value - (0.75 * source + (1 - 0.75 * 128 / 255) * 192)) <= 6

        s.send("Super+F")
        s.pixels((159, 120, 0), (160, 120, 61))
        s.finish()

    with session(config="window {\n opacity = 75%\n}\n") as s:
        s.client(64, "alpha")
        data = s.frame()

        for value, under in zip(data.pixel(80, 80), (21, 24, 30)):
            assert abs(value - (48 + (1 - 0.75 * 64 / 255) * under)) <= 1

        s.send("Super+F")
        s.pixels((80, 80, 64))
        s.finish()


def opacity_flow(session, binary, line):
    with session(config="window {\n opacity = 50%\n}\napp glass {\n opacity = 100%\n}\n") as s:
        path = Path(s.env["XDG_CONFIG_HOME"]) / "stilra/config"

        def configure(opacity, radius=0, frost=0):
            path.write_text(
                f"window {{\n opacity = {opacity}%\n blur = {radius}\n frost = {frost}%\n}}\n"
            )
            line(s.wm.stderr, b"^config ok$")

        image = s.path / "edge.ppm"
        write_edge_wallpaper(image)
        launch(s, binary, line, "-i", str(image), "-m", "stretch")
        background = s.frame()
        s.client(96, "--app-id", "glass")
        focus = (68, 164, 218)
        s.frame((0, 0, focus), (8, 8, 96), (310, 8, 96))
        configure(50)
        frame = s.frame((0, 0, focus))

        for x in (8, 310):
            assert abs(frame.pixel(x, 8)[0] - (96 + background.pixel(x, 8)[0]) / 2) <= 1

        configure(0)
        s.frame((8, 8, 0), (310, 8, 255), (0, 0, focus))
        configure(0, 20)
        data = s.frame((0, 0, focus))
        row = [data.pixel(x, 120)[0] for x in range(320)]
        assert 10 <= sum(24 < n < 231 for n in row[2:-2]) <= 80
        # Compare the central row to a sampled Gaussian convolution of the
        # wallpaper frame, including any resampling by the wallpaper client.
        sigma = 10
        weights = [math.exp(-j * j / (2 * sigma * sigma)) for j in range(-48, 49)]
        original = [background.pixel(x, 120)[0] for x in range(320)]
        errors = [
            abs(
                row[x]
                - sum(
                    w * original[min(319, max(0, x + j))] for j, w in zip(range(-48, 49), weights)
                )
                / sum(weights)
            )
            for x in range(2, 318)
        ]
        assert max(errors) < 28 and mean(errors) < 3, (max(errors), mean(errors))
        s.send("Super+F")
        s.frame((0, 0, 96), (8, 8, 96))
        assert any(e[0] == "blur" for e in s.finish())

    print(f"radius 20, Gaussian sigma 10: max {max(errors):.2f}, mean {mean(errors):.2f} levels")


def frost_flow(session, binary, line):
    frames = []

    for _ in range(2):
        with session(config="window {\n opacity = 0%\n blur = 20\n frost = 50%\n}\n") as s:
            s.client(96)
            data = s.frame()
            flat = [data.pixel(x, 120)[0] for x in range(4, 60)]
            assert 100 < mean(flat) < 112 and 1 < pvariance(flat) < 12
            frames.append(data)
            s.finish()

    assert frames[0] == frames[1]


def child_flow(session, mode, line):
    with session(config="window {\n opacity = 50%\n}\n") as s:
        window = s.client(95, mode)
        s.send("Escape")

        if mode == "sub":
            line(window.stderr, b"cached")
            s.send("Escape")
            line(window.stderr, b"applied")
            x = 13
        else:
            line(window.stderr, b"menu entered")
            x = 14

        data = s.frame()

        for value, background in zip(data.pixel(x, x), (21, 24, 30)):
            assert abs(value - (200 + (95 + background) / 2) / 2) <= 1

        s.finish()


def focus_flow(session, binary, line):
    with session(config="window {\n opacity = 75%\n blur = 24\n}\n") as s:
        for _ in range(2):
            client = s.process([binary, "surface", "still"], stdout=sp.PIPE)
            line(client.stdout, b"enter")

        before = s.frame()
        s.send("Super+Right")
        after = s.frame()
        assert before.pixel(0, 0) != after.pixel(0, 0)

        for y in range(2, 238):
            for left, right in ((2, 158), (162, 318)):
                assert after.crop(left, y, right - left, 1) == before.crop(left, y, right - left, 1)

        events = s.finish()
        focus = max(i for i, (name, _) in enumerate(events) if name == "focus")
        assert all(name != "blur-tiles" for name, _ in events[focus:]), events[focus:]


def named_flows(session, wallpaper, bench, line):
    """Effects flows by name, for the session-smoke runner."""
    return {
        "effects": lambda: opacity_flow(session, wallpaper, line),
        "effects-cache": lambda: cache_flow(session, wallpaper, line),
        "effects-prewarm": lambda: prewarm_flow(session, wallpaper, line),
        "effects-focus": lambda: focus_flow(session, bench, line),
        "effects-alpha": lambda: alpha_flow(session, wallpaper, line),
        "effects-frost": lambda: frost_flow(session, wallpaper, line),
        "effects-subsurface": lambda: child_flow(session, "sub", line),
        "effects-popup": lambda: child_flow(session, "popup", line),
    }
