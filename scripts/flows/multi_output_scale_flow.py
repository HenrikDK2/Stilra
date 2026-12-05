"""Two headless outputs at different scales (`--outputs 2`, 320x240 each,
WM-2 at scale 2): buffers at each output's physical size, the preferred scale
following a window across, and the pointer crossing in logical space."""

import re
import subprocess as sp
import tempfile
from pathlib import Path

from flow_session import BIN, HELPER, line, session
from capture_flow import Capture, FULL, background
from frame_pixels import Frame
from input_devices import EV_REL, REL_X, devices, motion
from picker_flow import FONT_CONFIG, picker_session, read_png, released
from portal_overlay_flow import open_picker, request_picker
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
            env={
                "WAYLAND_DEBUG": "1",
                "WM_WALLPAPER_MEASURE": "1",
                # Installing a default block in wm's config would start its companion.
                "XDG_CONFIG_HOME": str(s.path / "wallpaper-config"),
            },
            stderr=sp.PIPE,
        )
        enter = rb"wl_surface@(\d+)\.enter, \(wl_output@(\d+)\)"
        name = rb'wl_output@(\d+)\.name, \(Some\("WM-2"\)\)'
        request = rb"wl_surface@(\d+)\.frame\(wl_callback@(\d+)\)"
        done = rb"wl_callback@(\d+)\.done,"
        events = re.compile(b"|".join((enter, request, done, name)))
        outputs, callbacks, painted = {}, {}, set()
        moved_output = None

        # Enter reports output membership. Wait for a buffer frame callback
        # from each surface before sampling the composed pixels.
        while moved_output is None or len(outputs) < 2 or not outputs.keys() <= painted:
            surface, output, owner, callback, completed, named = events.search(
                line(wallpaper.stderr, events)
            ).groups()

            if surface is not None:
                assert surface not in outputs and output not in outputs.values(), outputs
                outputs[surface] = output
            elif owner is not None:
                callbacks[callback] = owner
            elif completed in callbacks:
                painted.add(callbacks.pop(completed))
            elif named is not None:
                moved_output = named

        color = bytes.fromhex("010203")
        s.frame((0, 0, color), (319, 239, color), (320, 0, color), (639, 239, color))

        config = s.path / "config/stilra/config"
        config.write_text(SCALE_2.replace("scale = 2", "scale = 2\n position = 500,40"))
        prefix = rb"wl_output@" + moved_output + rb"\."
        line(wallpaper.stderr, prefix + rb"geometry, \(500, 40, ")
        line(wallpaper.stderr, prefix + rb"mode, \([^,]+, 320, 240, ")
        line(wallpaper.stderr, prefix + rb"scale, \(2\)")
        line(wallpaper.stderr, prefix + rb"done")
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


def rotated_config(angle):
    return f"output WM-1 {{\n transform = {angle}\n}}\n"


def rotated_pixels(angle, open_session=session):
    width, height = (320, 240) if angle == 180 else (240, 320)
    native = {90: (223, 72), 180: (247, 143), 270: (96, 167)}[angle]
    native_bg = {90: (199, 32), 180: (287, 119), 270: (120, 207)}[angle]

    with open_session(config=rotated_config(angle)) as s:
        patch = background(s, 40)
        patch(48, 36, 96, 72, 200)
        displayed = s.frame((*native, 200), (*native_bg, 40))
        assert (displayed.width, displayed.height) == (320, 240)

        for capture_type, mode in ((Capture, "capture-shm"), (Screencopy, "screencopy-shm")):
            capture = capture_type(s, mode, size=f"{width} {height}")
            capture.request()
            damage, pixels = capture.frame()
            assert damage == f"0,0,{width},{height}", damage
            upright = Frame(width, height, pixels)
            assert upright.pixel(72, 96) == (200, 200, 200)
            assert upright.pixel(32, 120) == (40, 40, 40)
            capture.stop()

        trace = s.finish()

    assert ["output-transform", "WM-1", str(angle)] in trace


def outputs_rotate_90():
    rotated_pixels(90)


def outputs_rotate_180():
    rotated_pixels(180)


def outputs_rotate_270():
    rotated_pixels(270)


def outputs_rotated_pointer():
    for angle, delta in ((90, (0, -6)), (180, (-6, 0)), (270, (0, 6))):
        config = rotated_config(angle) + "input *mouse {\n accel = flat\n}\n"

        with devices(config, ("mouse", "Test Mouse")) as (s, client, fakes):
            mouse = fakes["mouse"]
            sp.run(
                [BIN / "wm-bench", "pointer", "move", "120", "120"],
                env=dict(s.env, WM_BENCH_SIZE="320x240" if angle == 180 else "240x320"),
                stdout=sp.DEVNULL,
                check=True,
            )
            line(client.stderr, rb"^enter$")
            mouse.send(10_000, (EV_REL, REL_X, 1))
            before = motion(client)
            mouse.send(20_000, (EV_REL, REL_X, 6))
            after = motion(client)
            assert (after[0] - before[0], after[1] - before[1]) == delta, (angle, before, after)
            s.finish()


def picker_second_output(transform="normal", expected_size=(320, 240)):
    """Pick WM-2 at scale 2 and save only its pixels at physical size."""
    output = SCALE_2.replace("scale = 2", f"scale = 2\n transform = {transform}")
    config = FONT_CONFIG + "\n" + output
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

            if transform == "90":
                request_picker(s, screenshot=True)
                line(s.portal_log, rb'wm_share_picker_v1@\d+\.output_transform.*"WM-2"\), 1')
                released(s)
            else:
                open_picker(s, screenshot=True)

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
            assert (width, height) == expected_size, (width, height)

            assert rgb.count(bytes([200] * 3)) > 100
            s.finish()


def picker_rotated_output():
    picker_second_output("90", (240, 320))


MULTI_OUTPUT_SCALE_FLOWS = (
    outputs_scale_buffers,
    outputs_scale_pointer,
    outputs_wallpaper,
    outputs_ext_capture,
    outputs_wlr_capture,
    outputs_rotate_90,
    outputs_rotate_180,
    outputs_rotate_270,
    outputs_rotated_pointer,
    picker_second_output,
    picker_rotated_output,
)
