"""Frame checks for tiled spacing on a 320 by 240 headless output."""

import subprocess as sp
import tempfile
from pathlib import Path


def neighbors(session, focus):
    with tempfile.TemporaryDirectory() as d:
        path = Path(d) / "layouts"
        path.write_text(
            "layout thin {\n columns = 1 1 1 17\n fill = 1st,2nd,3rd,1,3,1,3\n extra = 4th\n empty = keep\n}"
        )

        with session("--config", str(path)) as s:
            for i in range(7):
                s.client(40 + i)

            s.send("Super+Right")
            s.pixels((16, 0, focus))
            s.finish()


def run(session, line, bg, focus, dim):
    gaps = "gaps {\n inner = 7\n outer = 9\n}\n"

    def check(s, rects):
        frame = s.pixels()

        for y in range(240):
            expected = bytearray(bg * 320)

            for x, top, right, bottom, color in rects:
                if top <= y < bottom:
                    border = focus if color == max(r[-1] for r in rects) else dim
                    expected[3 * x : 3 * right] = border * (right - x)

                    if top + 2 <= y < bottom - 2:
                        expected[3 * (x + 2) : 3 * (right - 2)] = bytes([color]) * (
                            3 * (right - x - 4)
                        )

            assert frame[y * 960 : (y + 1) * 960] == expected, (y, rects)

    with session(config="") as s:
        path = s.path / "config/wm/config"
        s.client(31)
        check(s, [(0, 0, 320, 240, 31)])
        path.write_text(gaps)
        line(s.wm.stderr, b"^config ok$")
        check(s, [(9, 9, 311, 231, 31)])
        s.send("Super+Tab")
        check(s, [(88, 9, 232, 231, 31)])

        for n in range(2, 5):
            s.send("Super+Tab")
            s.client(30 + n)
            left = (9, 9, 156, 231, 30 + n)
            rows = {2: [(9, 231)], 3: [(9, 116), (123, 231)], 4: [(9, 78), (85, 154), (161, 231)]}
            check(s, [left, *((163, a, 311, b, 29 + n - i) for i, (a, b) in enumerate(rows[n]))])
            s.send("Super+Tab")
            centered = [(88, 9, 232, 231, 30 + n), (9, 9, 81, 231, 29 + n)]

            if n == 3:
                centered.append((239, 9, 311, 231, 31))

            if n == 4:
                centered.extend([(239, 9, 311, 116, 32), (239, 123, 311, 231, 31)])

            check(s, centered)

        s.send("Super+Right", "Super+Down")
        s.pixels((239, 123, focus))
        s.send("Super+Shift+Up")
        s.pixels((239, 9, focus), (242, 12, 31))
        s.send("Super+f")
        s.pixels((0, 0, 31), (319, 239, 31))
        s.send("Super+f")
        path.write_text("")
        line(s.wm.stderr, b"^config ok$")
        s.pixels((240, 0, focus), (319, 119, focus))
        s.finish()

        command = [s.wm.args[0], "--check-config", path]
        path.write_text("gaps {\n inner = -1\n outer = 2.5\n inmer = 3\n}")
        result = sp.run(command, env=s.env, capture_output=True, text=True)
        assert result.returncode == 1

        for location in ("2:10", "3:10", "4:2"):
            assert f"{path}:{location}:" in result.stderr, result.stderr

        assert "did you mean 'inner'?" in result.stderr

    with session(config=gaps) as s:
        s.client(31)
        s.client(63, "float")
        s.send("Super+t")
        s.pixels((0, 0, bg), (9, 9, dim), (118, 88, focus), (120, 90, 63))
        path = s.path / "config/wm/config"
        path.write_text("gaps {\n inner = 11\n outer = 20\n}")
        line(s.wm.stderr, b"^config ok$")
        s.pixels((9, 9, bg), (20, 20, dim), (118, 88, focus), (120, 90, 63))
        s.send("Super+t")
        s.pixels(
            (19, 20, bg),
            (20, 20, focus),
            (22, 22, 63),
            (153, 20, focus),
            (154, 20, bg),
            (164, 20, bg),
            (165, 20, dim),
            (167, 22, 31),
        )
        s.finish()

    custom = """layout four {
 columns = 1 1 1 1
 fill = 4,2,1
 extra = 1
 empty = keep
 gaps {
    inner = 4
 }
}
"""

    with session(config=custom + gaps) as s:
        for n in range(1, 5):
            s.client(30 + n)
            rects = [(238, 9, 311, 231, 30 + n)]

            if n >= 2:
                rects.append((85, 9, 158, 231, 29 + n))

            if n >= 3:
                rects.append((9, 9, 81, 118 if n == 4 else 231, 28 + n))

            if n == 4:
                rects.append((9, 122, 81, 231, 31))

            check(s, rects)

        path = s.path / "config/wm/config"
        path.write_text("gaps {\n inner = 9999999999999999\n outer = 9999\n}\n")
        line(s.wm.stderr, b"^config ok$")
        check(
            s,
            [
                (155, 112, 160, 128, 34),
                (160, 112, 165, 117, 33),
                (160, 117, 165, 122, 32),
                (160, 122, 165, 128, 31),
            ],
        )
        s.finish()
