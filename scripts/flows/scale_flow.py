"""Output scale flows on a 320 by 240 headless output: fractional and legacy
clients, pointer coordinates, popups, layer shell and scale reload."""

import subprocess as sp

from flow_session import BIN, HELPER, line, session

SCALE_125 = "output {\n scale = 1.25\n}\n"

# One tiled window: the 3 px border (2 logical px at 1.25) leaves 314x234 physical
# content at 3,3; 251x187 logical at 1.25.
CONTENT = (3, 3, 314, 234)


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
            "fractional buffer 314x234 logical 251x187 scale 150",
        )
        assert_columns(s.frame(), *CONTENT)
        trace = s.finish()

    assert ["output-scale", "1.25@256x192"] in trace, trace


def legacy():
    with session(config=SCALE_125) as s:
        client(s, "scale-legacy", "legacy buffer 251x187")
        frame = s.frame((3, 3, 50), (150, 120, 50), (167, 120, 200), (316, 236, 200))
        row = frame.row(120)[3 * 3 : 317 * 3 : 3]

        # A 251 px buffer covers all 314 content pixels; bilinear blends at
        # most two pixels across the 50 -> 200 edge (at 125.5 x 1.25 = 156.9).
        assert list(row) == sorted(row), row
        assert sum(1 for gray in row if gray not in (50, 200)) <= 2, row
        s.finish()


def vulkan_damage(open_session):
    config = "output {\n scale = 1.5\n}\n"

    with open_session("--size", "480x360", config=config) as s:
        patch = s.process([HELPER, "0", "patch"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(patch.stderr, b"background ready")
        s.frame((150, 150, 0), (0, 0, 0))

        patch.stdin.write(b"100 100 8 8 240\n")
        patch.stdin.flush()
        line(patch.stderr, b"patch shown")
        frame = s.frame((156, 156, 240), (148, 156, 0), (163, 156, 0), (156, 148, 0))

        # A patch starting at native 100 contributes 1/6 and 5/6 to the
        # adjacent output pixels. Check both axes and the filter corner.
        edge = (
            (149, 156, 40),
            (150, 156, 200),
            (156, 149, 40),
            (156, 150, 200),
            (149, 149, 7),
            (162, 156, 40),
        )

        for x, y, gray in edge:
            pixel = frame.pixel(x, y)
            assert all(abs(channel - gray) <= 1 for channel in pixel), (x, y, pixel)

        s.finish()


def pointer():
    with session(config=SCALE_125) as s:
        window = client(s, "scale-legacy", "legacy buffer 251x187")
        sp.run(
            [BIN / "wm-bench", "pointer", "move", "103", "53"],
            env=s.env,
            stdout=sp.DEVNULL,
            check=True,
        )
        # Physical 100,50 inside the content at 3,3 is logical 80,40.
        line(window.stderr, b"motion 80.00 40.00")
        s.finish()


def popup():
    with session(config=SCALE_125) as s:
        client(s, "scale-popup", "popup configure 10 10 20 20", "popup drawn")
        # Logical 10,10 inside content at 3,3 is physical 16,16; 20 px is 25.
        s.frame((15, 15, 95), (16, 16, 200), (40, 40, 200), (41, 41, 95))
        s.finish()


def layer():
    with session(config=SCALE_125) as s:
        client(s, "scale-layer", "layer buffer 320x25")
        # The 20 px zone reserves 25 physical rows; the tile starts below it, border 3.
        window = client(
            s, "scale-fractional", "fractional buffer 314x209 logical 251x167 scale 150"
        )
        frame = s.frame((0, 0, 255), (319, 24, 255))
        assert_columns(frame, 3, 28, 314, 209)
        window.kill()
        s.finish()


def reload():
    with session(config=SCALE_125) as s:
        window = client(
            s, "scale-fractional", "fractional buffer 314x234 logical 251x187 scale 150"
        )
        (s.path / "config/stilra/config").write_text("output {\n scale = 2\n}\n")
        line(s.wm.stderr, b"^config ok$")
        line(window.stderr, b"fractional buffer 312x232 logical 156x116 scale 240")
        # Scale 2: the border is 4 px, so the content is 312x232 at 4,4.
        assert_columns(s.frame(), 4, 4, 312, 232)
        window.kill()
        window.wait()
        client(s, "scale-legacy", "output scale 2 logical 160x120", "legacy buffer 156x116")
        trace = s.finish()

    scales = [row[1:] for row in trace if row[0] == "output-scale"]
    assert scales == [["1.25@256x192"], ["2@160x120"]], scales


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
