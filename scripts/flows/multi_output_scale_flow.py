"""Two headless outputs at different scales (`--outputs 2`, 320x240 each,
WM-2 at scale 2): buffers at each output's physical size, the preferred scale
following a window across, and the pointer crossing in logical space."""

import re
import subprocess as sp
import tempfile
from pathlib import Path

from flow_session import BIN, HELPER, line, session
from capture_flow import Capture, FULL, background
from picker_flow import FONT_CONFIG, open_picker, picker_session, read_png, released
from screencopy_flow import Screencopy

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


def capture_output(capture_type, mode):
    with session("--outputs", "2", config=SCALE_2) as s:
        left = background(s, 40)
        pointer(s, "move", 400, 60)
        right = s.process(
            [HELPER, "shared-window", "capture-right", "120", "plain", "156x116"],
            stdin=sp.PIPE,
            stderr=sp.PIPE,
        )
        line(right.stderr, b"window ready")
        capture = capture_type(s, mode, output=1)
        capture.request()
        damage, pixels = capture.frame()
        assert damage == FULL, damage
        assert pixels == s.frame().crop(320, 0, 320, 240).data

        capture.request()
        left(0, 0, 16, 16, 50)
        right.stdin.write(b"16 16 8 8 200\n")
        right.stdin.flush()
        line(right.stderr, b"frame done")
        damage, pixels = capture.frame()
        assert damage and damage != FULL, damage
        assert pixels == s.frame().crop(320, 0, 320, 240).data

        if capture_type is Screencopy:
            capture.request("r 16 20 32 24")
            damage, pixels = capture.frame()
            assert damage == "0,0,64,48", damage
            assert pixels == s.frame().crop(352, 40, 64, 48).data

        capture.stop()
        s.finish()


def outputs_ext_capture():
    capture_output(Capture, "capture-shm")


def outputs_wlr_capture():
    capture_output(Screencopy, "screencopy-shm")


def picker_second_output():
    """Pick WM-2 at scale 2 and save only its pixels at physical size."""
    config = FONT_CONFIG + "\n" + SCALE_2
    size = (320, 240)

    with tempfile.TemporaryDirectory(prefix="wm-shots-") as pictures:
        env = {"XDG_PICTURES_DIR": pictures, "WAYLAND_DEBUG": None}

        with picker_session(config=config, env=env, size=size, outputs=2) as s:
            s.client(120)
            s.send("Super+2")
            s.client(200)
            s.send("Super+1")
            listener = s.process([HELPER, "control-ext", "listen"], stderr=sp.PIPE)
            line(listener.stderr, b"control ready")
            open_picker(s)
            s.send("ctrl+1")
            line(s.portal_log, rb'-> wm_share_v1@\d+\.output_source.*"WM-2"')
            released(s)
            s.send("2")
            released(s)
            s.send("Return")
            line(s.portal_log, rb'-> wm_share_v1@\d+\.output_source.*"WM-2"')
            line(s.portal_log, rb"-> wm_share_v1@\d+\.still_source")
            line(listener.stderr, b"control selection image/png png")
            saved = list((Path(pictures) / "Screenshots").glob("*.png"))
            assert len(saved) == 1, saved
            width, height, rgb = read_png(saved[0])
            assert (width, height) == size, (width, height)

            assert rgb.count(bytes([200] * 3)) > 100
            s.finish()


MULTI_OUTPUT_SCALE_FLOWS = (
    outputs_scale_buffers,
    outputs_scale_pointer,
    outputs_wallpaper,
    outputs_ext_capture,
    outputs_wlr_capture,
    picker_second_output,
)
