"""Measure edge spread and verify window effects in private compositor sessions."""

import math
import subprocess as sp
from pathlib import Path
from statistics import mean, pvariance

from wallpaper_flow import launch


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
        before = s.pixels()
        s.client(80, "float", "tool")
        after = s.pixels()

        for y in range(240):
            a = y * 320 * 3
            intervals = [(0, 118), (202, 320)] if 88 <= y < 152 else [(0, 320)]

            for left, right in intervals:
                pixels = slice(a + left * 3, a + right * 3)
                assert after[pixels] == before[pixels]

        assert 12 < after[(120 * 320 + 159) * 3] < 242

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
        assert after == s.pixels()
        patch(313, 220, 1, 1, 65)
        s.pixels((313, 220, 65))
        patch(181, 91, 5, 4, 0)
        final = s.pixels()
        assert final[(93 * 320 + 183) * 3] < after[(93 * 320 + 183) * 3]
        counts = [int(n) for e, n in s.finish() if e == "blur-tiles"]
        assert counts == [6, 1], counts


def alpha_flow(session, binary, line):
    rules = "window {\n opacity = 0%\n frost = 100%\n}\napp org.* {\n opacity = 100%\n blur = 20\n}\napp org.glass {\n frost = 0%\n}\n"

    with session(config=rules) as s:
        image = s.path / "edge.ppm"
        image.write_bytes(b"P6\n320 1\n255\n" + bytes([0] * 480 + [255] * 480))
        launch(s, binary, line, "-i", str(image), "-m", "stretch")
        s.client(61, "glass-alpha", "org.glass")
        data = s.pixels((163, 120, 61), (300, 120, 61), (15, 120, 0))
        assert 50 < data[(120 * 320 + 159) * 3] < 180
        p = (120 * 320 + 48) * 3
        assert data[p : p + 3] == bytes((32, 24, 16))
        path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"
        path.write_text("window {\n opacity = 75%\n blur = 20\n frost = 100%\n}\n")
        line(s.wm.stderr, b"^config ok$")
        frame = s.pixels()

        # The unblurred source is black here. Frost is neutral gray with one
        # shared noise sample across channels, weighted by 1 - .75 * 128/255.
        for value, source in zip(frame[p : p + 3], (32, 24, 16)):
            assert abs(value - (0.75 * source + (1 - 0.75 * 128 / 255) * 192)) <= 6

        s.send("Super+F")
        s.pixels((159, 120, 0), (160, 120, 61))
        s.finish()

    with session(config="window {\n opacity = 75%\n}\n") as s:
        s.client(64, "alpha")
        data = s.pixels()
        p = (80 * 320 + 80) * 3

        for value, under in zip(data[p : p + 3], (21, 24, 30)):
            assert abs(value - (48 + (1 - 0.75 * 64 / 255) * under)) <= 1

        s.send("Super+F")
        s.pixels((80, 80, 64))
        s.finish()


def opacity_flow(session, binary, line):
    with session(config="window {\n opacity = 50%\n}\napp glass {\n opacity = 100%\n}\n") as s:
        path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"

        def configure(opacity, radius=0, frost=0):
            path.write_text(
                f"window {{\n opacity = {opacity}%\n blur = {radius}\n frost = {frost}%\n}}\n"
            )
            line(s.wm.stderr, b"^config ok$")

        image = s.path / "edge.ppm"
        image.write_bytes(b"P6\n320 1\n255\n" + bytes([0] * 480 + [255] * 480))
        launch(s, binary, line, "-i", str(image), "-m", "stretch")
        background = s.pixels()
        s.client(96, "--app-id", "glass")
        focus = bytes([68, 164, 218])
        s.pixels((0, 0, focus), (8, 8, 96), (310, 8, 96))
        configure(50)
        frame = s.pixels((0, 0, focus))

        for x in (8, 310):
            i = (8 * 320 + x) * 3
            assert abs(frame[i] - (96 + background[i]) / 2) <= 1

        configure(0)
        s.pixels((8, 8, 0), (310, 8, 255), (0, 0, focus))
        configure(0, 20)
        data = s.pixels((0, 0, focus))
        row = list(data[120 * 320 * 3 : 121 * 320 * 3 : 3])
        assert 10 <= sum(24 < n < 231 for n in row[2:-2]) <= 80
        # Compare the central row to a sampled Gaussian convolution of the
        # wallpaper frame, including any resampling by the wallpaper client.
        sigma = 10
        weights = [math.exp(-j * j / (2 * sigma * sigma)) for j in range(-48, 49)]
        original = background[120 * 320 * 3 : 121 * 320 * 3 : 3]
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
        s.pixels((0, 0, 96), (8, 8, 96))
        assert any(e[0] == "blur" for e in s.finish())

    print(f"radius 20, Gaussian sigma 10: max {max(errors):.2f}, mean {mean(errors):.2f} levels")


def frost_flow(session, binary, line):
    frames = []

    for _ in range(2):
        with session(config="window {\n opacity = 0%\n blur = 20\n frost = 50%\n}\n") as s:
            s.client(96)
            data = s.pixels()
            flat = data[120 * 320 * 3 + 12 : 120 * 320 * 3 + 180 : 3]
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

        data = s.pixels()
        pixel = data[(x * 320 + x) * 3 : (x * 320 + x) * 3 + 3]

        for value, background in zip(pixel, (21, 24, 30)):
            assert abs(value - (200 + (95 + background) / 2) / 2) <= 1

        s.finish()


def focus_flow(session, binary, line):
    with session(config="window {\n opacity = 75%\n blur = 24\n}\n") as s:
        for _ in range(2):
            client = s.process([binary, "surface", "still"], stdout=sp.PIPE)
            line(client.stdout, b"enter")

        before = s.pixels()
        s.send("Super+Right")
        after = s.pixels()
        assert before[:3] != after[:3]

        for y in range(2, 238):
            for left, right in ((2, 158), (162, 318)):
                span = slice((320 * y + left) * 3, (320 * y + right) * 3)
                assert before[span] == after[span]

        events = s.finish()
        focus = max(i for i, (name, _) in enumerate(events) if name == "focus")
        assert all(name != "blur-tiles" for name, _ in events[focus:]), events[focus:]
