"""Color tuning on the headless SDR output: night, brightness, ICC matrix and response."""

import struct
import subprocess as sp

from color_icc_flow import (
    P3,
    assert_lut_patches,
    lut_profile,
    matrix_profile,
    profile,
    reverse_profile,
    xyz_tag,
)
from color_night_flow import ON, clock
from color_tuning_flow import PATCH, reconfigure, show_patch
from flow_session import HELPER, line, session

# sRGB colorants adapted to D50 (ICC PCS).
SRGB_D50 = [(0.4360, 0.2225, 0.0139), (0.3851, 0.7169, 0.0971), (0.1431, 0.0606, 0.7141)]

# sRGB red in Display P3 linear light.
RED_IN_P3 = (0.8225, 0.0332, 0.0171)

GAMMA = 2.2


def code(light):
    """8-bit gamma 2.2 code of a relative light."""
    return round(255 * light ** (1 / GAMMA))


def assert_near(got, expected, tolerance=3):
    assert all(abs(g - e) <= tolerance for g, e in zip(got, expected)), (got, expected)


def patch_pixel(s, color):
    show_patch(s, color)

    return s.frame().pixel(*PATCH)


def gamma_profile(gamma):
    """sRGB primaries with a pure power response of `gamma` on every channel."""
    names = (b"rXYZ", b"gXYZ", b"bXYZ")
    tags = [(name, xyz_tag(xyz)) for name, xyz in zip(names, SRGB_D50)]
    curve = b"curv\0\0\0\0" + struct.pack(">IH", 1, round(gamma * 256))

    for name in (b"rTRC", b"gTRC", b"bTRC"):
        tags.append((name, curve))

    return profile(tags)


def write_profile(s, name, data):
    path = s.path / name
    path.write_bytes(data)
    reconfigure(s, f"output {{\n icc = {path}\n}}\n")


def color_sdr_night():
    # Neutral SDR output shows the client color unchanged.
    with session(config="") as s:
        assert_near(patch_pixel(s, "255 255 255"), (255, 255, 255), 0)
        s.finish()

    # Night light shifts white warm: red stays, blue drops most. Reload clears it.
    with session(config=ON + "}\n") as s:
        red, green, blue = patch_pixel(s, "255 255 255")
        assert red >= 253 and blue < green < red, (red, green, blue)

        reconfigure(s, "")
        assert_near(s.frame().pixel(*PATCH), (255, 255, 255), 0)
        s.finish()

    # A schedule outside the night leaves the output neutral.
    schedule = ON + " night-from = 21:00\n night-to = 07:00\n"

    env = {"TZ": "UTC", "WM_TEST_CLOCK": clock(12), "WM_TEST_TIME_SCALE": "1"}

    with session(env=env, config=schedule + "}\n") as s:
        assert_near(patch_pixel(s, "255 255 255"), (255, 255, 255), 1)
        s.finish()


def color_sdr_brightness():
    # Brightness scales light: half the light is 0.5^(1/2.2) of the code.
    with session(config="output {\n brightness = 50%\n}\n") as s:
        white = code(0.5)
        assert_near(patch_pixel(s, "255 255 255"), (white,) * 3, 2)
        assert_near(patch_pixel(s, "0 0 0"), (0, 0, 0), 0)

        reconfigure(s, "")
        assert_near(s.frame().pixel(*PATCH), (0, 0, 0), 0)
        assert_near(patch_pixel(s, "255 255 255"), (255, 255, 255), 0)
        s.finish()


def color_sdr_icc():
    with session(config="") as s:
        assert_near(patch_pixel(s, "255 0 0"), (255, 0, 0), 0)

        # Matrix profile of a Display P3 panel: sRGB red re-expressed in its primaries.
        write_profile(s, "p3.icc", matrix_profile(P3))
        assert_near(s.frame().pixel(*PATCH), [code(v) for v in RED_IN_P3], 4)
        assert_near(patch_pixel(s, "255 255 255"), (255, 255, 255), 1)

        # Vividness stretches toward the display gamut: red moves back toward full drive.
        reconfigure(s, f"output {{\n icc = {s.path / 'p3.icc'}\n vividness = 100\n}}\n")
        assert_near(patch_pixel(s, "255 0 0"), (255, 0, 0), 1)

        # A rejected profile is logged and leaves the output uncorrected.
        (s.path / "bad.icc").write_bytes(b"not a profile")
        config = s.path / "config/stilra/config"
        config.write_text(f"output {{\n icc = {s.path / 'bad.icc'}\n}}\n")
        line(s.wm.stderr, b"^icc .*bad.icc: ")
        line(s.wm.stderr, b"^config ok$")
        assert_near(patch_pixel(s, "255 0 0"), (255, 0, 0), 0)

        show_patch(s, "255 255 0")
        write_profile(s, "lut.icc", lut_profile(P3))
        additive = s.frame().pixel(*PATCH)
        write_profile(s, "lut.icc", lut_profile(P3, interaction=0.25))
        mixed = s.frame().pixel(*PATCH)
        assert mixed[0] + 8 < additive[0], (mixed, additive)
        assert_lut_patches(
            s,
            [
                (157, 255, 21),
                (119, 165, 15),
                (19, 100, 221),
                (42, 2, 43),
                (0, 0, 0),
                (245, 243, 244),
            ],
        )

        show_patch(s, "255 255 0")
        write_profile(s, "lut.icc", reverse_profile())
        red, green, blue = s.frame().pixel(*PATCH)
        assert 0 < red < green == blue, (red, green, blue)
        s.finish()


def color_panel_control():
    """The panel dims the output and toggles night light over wm_panel_v1; reload resets both."""
    with session(config="") as s:
        panel = s.process([HELPER, "panel-color"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(panel.stderr, b"^brightness 100$")
        line(panel.stderr, b"^night-light 0 0$")
        line(panel.stderr, b"^synced$")

        def send(text, *events):
            panel.stdin.write(f"{text}\n".encode())
            panel.stdin.flush()

            for event in events:
                line(panel.stderr, event)

            line(panel.stderr, b"^synced$")

        show_patch(s, "255 255 255")

        send("b 50", b"^brightness 50$")
        assert_near(s.frame().pixel(*PATCH), (code(0.5),) * 3, 2)

        # Out of range requests change nothing and send nothing.
        send("b 5")
        send("n 1 9000")
        assert_near(s.frame().pixel(*PATCH), (code(0.5),) * 3, 2)

        send("n 1 3400", b"^night-light 1 3400$")
        red, green, blue = s.frame().pixel(*PATCH)
        assert blue < green < red, (red, green, blue)

        send("n 0 0", b"^night-light 0 0$")
        assert_near(s.frame().pixel(*PATCH), (code(0.5),) * 3, 2)

        # A config reload makes the config the base again.
        send("n 1 0", b"^night-light 1 3400$")
        reconfigure(s, "")
        send("s", b"^brightness 100$", b"^night-light 0 0$")
        assert_near(s.frame().pixel(*PATCH), (255, 255, 255), 0)

        panel.stdin.write(b"x\n")
        panel.stdin.flush()
        assert panel.wait() == 0
        s.finish()


def color_sdr_response(open_session=session):
    # A display with gamma 2.4 needs a brighter code for the same light.
    with open_session(config="") as s:
        write_profile(s, "gamma24.icc", gamma_profile(2.4))
        mid = patch_pixel(s, "128 128 128")[0]
        light = (128 / 255) ** GAMMA
        expected = round(255 * light ** (1 / 2.4))
        assert abs(mid - expected) <= 3, (mid, expected)

        # Black and white are fixed points.
        assert_near(patch_pixel(s, "255 255 255"), (255, 255, 255), 1)
        assert_near(patch_pixel(s, "0 0 0"), (0, 0, 0), 1)
        s.finish()
