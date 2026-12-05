"""Two headless outputs at different scales (`--outputs 2`, 320x240 each,
WM-2 at scale 2): buffers at each output's physical size, the preferred scale
following a window across, and the pointer crossing in logical space."""

import re
import subprocess as sp

from flow_session import BIN, HELPER, line, session

SCALE_2 = "output WM-2 {\n scale = 2\n}\n"

# WM-1 is logical 0,0 320x240; WM-2 logical 320,0 160x120. Pointer commands
# take logical coordinates over the 480x240 logical bounding box.
LOGICAL = {"WM_BENCH_SIZE": "480x240"}


def pointer(s, *args):
    """One pointer command in logical coordinates; returns after wm handled it."""
    env = dict(s.env, **LOGICAL)
    sp.run([BIN / "wm-bench", "pointer", *map(str, args)], env=env, stdout=sp.DEVNULL, check=True)


def client(s, mode, *ready):
    process = s.process([HELPER, mode], stderr=sp.PIPE)

    for text in ready:
        line(process.stderr, text.encode())

    return process


def outputs_scale_buffers():
    """Each window draws at its output's scale; moving it across changes the preferred scale."""
    with session("--outputs", "2", config=SCALE_2) as s:
        # Scale 1: the 2 px border leaves 316x236.
        left = client(s, "scale-fractional", "fractional buffer 316x236 logical 316x236 scale 120")

        # Scale 2: the 4 px border leaves 312x232 physical, 156x116 logical.
        pointer(s, "move", 400, 60)
        right = client(s, "scale-fractional", "fractional buffer 312x232 logical 156x116 scale 240")

        # Moved onto WM-1 it shares the output and redraws at scale 1.
        s.send("Super+Shift+Left")
        line(right.stderr, b"fractional buffer 156x236 logical 156x236 scale 120")
        line(left.stderr, b"fractional buffer 156x236 logical 156x236 scale 120")
        trace = s.finish()

    right = "output WM-2 canvas 320,0 320x240 logical 320,0 scale 2".split()
    assert right in trace, trace


def outputs_scale_pointer():
    """The pointer crosses into the scale-2 output; motion arrives in its logical units."""
    with session("--outputs", "2", config=SCALE_2) as s:
        pointer(s, "move", 400, 60)
        window = client(s, "scale-legacy", "legacy buffer 156x116")

        # Logical 400,60 is canvas 480,120; the content starts at canvas 324,4.
        pointer(s, "move", 401, 61)
        line(window.stderr, b"motion 79.00 59.00")
        trace = s.finish()

    assert ["output-focus", "WM-2"] in trace, trace


def outputs_wallpaper():
    """The wallpaper covers each output with its own surface, which enters only that output."""
    with session("--outputs", "2", config=SCALE_2) as s:
        wallpaper = s.process(
            [BIN / "wallpaper", "-m", "solid", "-c", "#010203"],
            env={"WAYLAND_DEBUG": "1"},
            stderr=sp.PIPE,
        )
        enter = rb"wl_surface@(\d+)\.enter, \(wl_output@(\d+)\)"
        first = re.search(enter, line(wallpaper.stderr, enter)).groups()
        second = re.search(enter, line(wallpaper.stderr, enter)).groups()

        # Two surfaces, two outputs.
        assert first[0] != second[0] and first[1] != second[1], (first, second)

        color = bytes.fromhex("010203")
        s.frame((0, 0, color), (319, 239, color), (320, 0, color), (639, 239, color))
        s.finish()

    # No surface entered a second output.
    rest = wallpaper.stderr.read()
    assert not re.search(enter, rest), rest


MULTI_OUTPUT_SCALE_FLOWS = (outputs_scale_buffers, outputs_scale_pointer, outputs_wallpaper)
