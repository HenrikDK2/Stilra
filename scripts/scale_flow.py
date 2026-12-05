"""Output scale flows on a 320 by 240 headless output: fractional and legacy
clients, pointer coordinates, popups, layer shell and scale reload."""

import subprocess as sp

from flow_session import BIN, HELPER, line, session

SCALE_125 = "output {\n scale = 1.25\n}\n"

# One tiled window: 316x236 physical content at 2,2; 253x189 logical at 1.25.
CONTENT = (2, 2, 316, 236)


def columns(x):
    """Gray of the fractional client's one-pixel column pattern."""
    return 40 if x % 2 == 0 else 200


def assert_columns(frame, left, top, width, height):
    """The fractional pattern lands 1:1: no blur, no shift, no padding."""
    expected = b"".join(bytes([columns(x)] * 3) for x in range(width))

    for y in (top, top + height // 2, top + height - 1):
        row = frame.row(y)
        assert row[left * 3 : (left + width) * 3] == expected, y


def client(s, mode, *ready):
    process = s.process([HELPER, mode], stderr=sp.PIPE)

    for text in ready:
        line(process.stderr, text.encode())

    return process


def fractional():
    with session(config=SCALE_125) as s:
        client(
            s,
            "scale-fractional",
            "output scale 2 logical 256x192",
            "fractional buffer 316x236 logical 253x189 scale 150",
        )
        assert_columns(s.frame(), *CONTENT)
        trace = s.finish()

    assert ["output-scale", "1.25", "logical=256x192"] in trace, trace


def legacy():
    with session(config=SCALE_125) as s:
        client(s, "scale-legacy", "legacy buffer 253x189")
        frame = s.frame((2, 2, 50), (150, 120, 50), (167, 120, 200), (317, 237, 200))
        row = frame.row(120)[2 * 3 : 318 * 3 : 3]

        # A 253 px buffer covers all 316 content pixels; bilinear blends at
        # most two pixels across the 50 -> 200 edge (at 126 x 1.25 = 157.5).
        assert list(row) == sorted(row), row
        assert sum(1 for gray in row if gray not in (50, 200)) <= 2, row
        s.finish()


def pointer():
    with session(config=SCALE_125) as s:
        window = client(s, "scale-legacy", "legacy buffer 253x189")
        sp.run(
            [BIN / "wm-bench", "pointer", "move", "102", "52"],
            env=s.env,
            stdout=sp.DEVNULL,
            check=True,
        )
        # Physical 100,50 inside the content is logical 80,40.
        line(window.stderr, b"motion 80.00 40.00")
        s.finish()


def popup():
    with session(config=SCALE_125) as s:
        client(s, "scale-popup", "popup configure 10 10 20 20", "popup drawn")
        # Logical 10,10 inside content at 2,2 is physical 15,15; 20 px is 25.
        s.frame((14, 14, 95), (15, 15, 200), (39, 39, 200), (40, 40, 95))
        s.finish()


def layer():
    with session(config=SCALE_125) as s:
        client(s, "scale-layer", "layer buffer 320x25")
        # The 20 px zone reserves 25 physical rows; the tile starts below it.
        window = client(
            s, "scale-fractional", "fractional buffer 316x211 logical 253x169 scale 150"
        )
        frame = s.frame((0, 0, 255), (319, 24, 255))
        assert_columns(frame, 2, 27, 316, 211)
        window.kill()
        s.finish()


def reload():
    with session(config=SCALE_125) as s:
        window = client(
            s, "scale-fractional", "fractional buffer 316x236 logical 253x189 scale 150"
        )
        (s.path / "config/wm/config").write_text("output {\n scale = 2\n}\n")
        line(s.wm.stderr, b"^config ok$")
        line(window.stderr, b"fractional buffer 316x236 logical 158x118 scale 240")
        assert_columns(s.frame(), *CONTENT)
        window.kill()
        window.wait()
        client(s, "scale-legacy", "output scale 2 logical 160x120", "legacy buffer 158x118")
        trace = s.finish()

    scales = [row[1:] for row in trace if row[0] == "output-scale"]
    assert scales == [["1.25", "logical=256x192"], ["2", "logical=160x120"]], scales


def game():
    """A fullscreen game at native size keeps direct presentation; a scale-1
    fullscreen buffer is upscaled by composition instead."""
    for mode, size, direct in (
        ("scale-game", "320x240", True),
        ("scale-game-legacy", "256x192", False),
    ):
        with session(config=SCALE_125) as s:
            client(s, mode, f"game buffer {size}")
            assert s.pixels() == bytes([95]) * (320 * 240 * 3)
            presents = [row[1] for row in s.finish() if row[0] == "present"]

        assert ("path=direct" in presents) == direct, (mode, presents)


def named_flows():
    """Scale flows by name, for the session-smoke runner."""
    return {
        "scale-fractional": fractional,
        "scale-legacy": legacy,
        "scale-pointer": pointer,
        "scale-popup": popup,
        "scale-layer": layer,
        "scale-reload": reload,
        "scale-game": game,
    }
