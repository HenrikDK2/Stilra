"""HDR output versus SDR mode: tagged sRGB, HDR passthrough, brightness, night light and ICC.

The pointer is not here: the headless backend draws none into frames, and the KMS and
nested sprite paths need a real or nested display.
"""

import re
import shutil
import struct
from contextlib import contextmanager
from pathlib import Path

from apps import application
from frame_settle import quiet_frame
from hdr_sdr_match import TOLERANCE, WHITE, edid, expected, solid
from visuals import config_edit, deadline

SWATCH = (200, 40, 90)
PQ_PASSTHROUGH = (594, 594, 594)
GRID = 8


def flow_client(desktop):
    return Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"


@contextmanager
def fixture(desktop):
    path = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/fixture.edid"
    path.write_bytes(edid())

    try:
        yield
    finally:
        path.unlink(missing_ok=True)


def hdr_config(*, hdr, extra=""):
    def edit(text):
        tuned = re.sub(r"(?m)^output \{", f"output {{\n{extra}", text, count=1)

        return tuned + f"\noutput WM-1 {{\n hdr = {'yes' if hdr else 'no'}\n}}\n"

    return edit


def near(got, want, tolerance=TOLERANCE):
    return all(abs(g - w) <= tolerance for g, w in zip(got, want))


def find(frame, want):
    """The first grid pixel within tolerance of `want`, else `None`."""
    for y in range(0, frame.height, GRID):
        for x in range(0, frame.width, GRID):
            if near(frame.pixel(x, y), want):
                return frame.pixel(x, y), (x, y)

    return None


def seen(frame):
    return sorted(
        {frame.pixel(x, y) for y in range(0, frame.height, 64) for x in range(0, frame.width, 64)}
    )


def wait_for(desktop, *wants, what):
    last = []

    def present(frame):
        last[:] = [seen(frame)]

        return all(find(frame, want) for want in wants)

    try:
        with deadline(f"{what} never appeared", 10):
            return desktop.until_frame(present)
    except AssertionError as error:
        raise AssertionError(f"{what}: wanted {wants}, frame showed {last}") from error


def tagged(desktop):
    desktop.step("sRGB-tagged and untagged windows give the same PQ codes; HDR content passes")
    flow = flow_client(desktop)
    want = expected(SWATCH, True)
    found = {}

    for kind in ("color-swatch-none", "color-swatch-srgb"):
        with application(desktop, [flow, kind, *map(str, SWATCH)]):
            frame = wait_for(desktop, want, what=kind)
            found[kind] = find(frame, want)[0]

    assert found["color-swatch-none"] == found["color-swatch-srgb"], found
    sdr = [flow, "color-swatch-none", *map(str, SWATCH)]

    with application(desktop, sdr), application(desktop, [flow, "color-patch-uniform"]):
        wait_for(desktop, want, PQ_PASSTHROUGH, what="SDR window beside PQ passthrough")


def pq_nits(code):
    m1, m2 = 2610 / 16384, 2523 / 4096 * 128
    c1, c2, c3 = 3424 / 4096, 2413 / 4096 * 32, 2392 / 4096 * 32
    power = (code / 1023) ** (1 / m2)

    return 10000 * (max(power - c1, 0) / (c2 - c3 * power)) ** (1 / m1)


def shot(desktop, previous, color):
    """The next corner pixel that left the blue wallpaper for `color`: gray stays near-neutral."""

    def arrived(frame):
        red, green, blue = frame.pixel(120, 120)
        gray = len(set(color)) == 1
        ok = max(red, green, blue) - min(red, green, blue) <= 0.45 * max(red, green, blue, 1)

        return frame.pixel(120, 120) != previous and (ok if gray else red > 1.3 * blue)

    with deadline("wallpaper color did not arrive", 8):
        frame = desktop.until_frame(arrived)

    return frame.pixel(120, 120)


def icc_profile():
    """A matrix display profile with Display P3 colorants (D50) and the default 2.2 response."""
    colorants = ((0.5151, 0.2412, -0.0011), (0.2920, 0.6922, 0.0419), (0.1571, 0.0666, 0.7841))

    def fixed(values):
        return b"".join(struct.pack(">i", round(value * 65536)) for value in values)

    header = bytearray(128)
    header[8:12] = bytes([2, 0x40, 0, 0])
    header[12:16], header[16:20], header[20:24] = b"mntr", b"RGB ", b"XYZ "
    header[36:40] = b"acsp"
    header[68:80] = fixed((0.9642, 1.0, 0.8249))
    table = struct.pack(">I", 3)
    data = b""

    for tag, xyz in zip((b"rXYZ", b"gXYZ", b"bXYZ"), colorants):
        table += tag + struct.pack(">II", 128 + 40 + len(data), 20)
        data += b"XYZ \0\0\0\0" + fixed(xyz)

    profile = bytearray(bytes(header) + table + data)
    profile[0:4] = struct.pack(">I", len(profile))

    return bytes(profile)


def tuning(desktop, extra, label, native=False):
    desktop.step(f"brightness and night light on HDR match the SDR-mode codes ({label})")
    colors = [(46, 46, 46), (128, 128, 128), (220, 220, 220)]
    codes = {False: {}, True: {}}

    for on in (False, True):
        for color in colors:

            def edit(text, on=on, color=color):
                return solid(color)(hdr_config(hdr=on, extra=extra)(text))

            # Frames from before the edit equal `previous` and are skipped.
            previous = desktop.until_frame(lambda _: True).pixel(120, 120)

            with config_edit(desktop, edit):
                shot(desktop, previous, color)
                # Fades and crossfades finish: no frame for a second.
                quiet_frame(desktop, "", 0, 1.0)
                codes[on][color] = desktop.until_frame(lambda _: True).pixel(120, 120)

    # Night light tints the gray: undo the panel-to-BT.2020 matrix of the native gamut,
    # as SDR mode shows its codes on the panel primaries.
    if native:
        from hdr_decode import decoder

        decode = decoder(True)
    else:

        def decode(codes):
            return tuple(round(255 * (pq_nits(c) / WHITE) ** (1 / 2.2)) for c in codes)

    for color in colors:
        scaled = decode(codes[True][color])
        sdr = codes[False][color]
        assert near(scaled, sdr, 3), (
            f"{label} {color}: HDR {codes[True][color]} -> {scaled}, SDR {sdr}"
        )


def parity(desktop):
    with fixture(desktop):
        with config_edit(desktop, hdr_config(hdr=True, extra=" sdr-gamut = native\n")):
            tagged(desktop)

        base = " brightness = 60\n night-temperature = 4200\n"
        tuning(desktop, base + " sdr-gamut = native\n", "native gamut", native=True)
        profile = desktop.home / "panel.icc"
        profile.write_bytes(icc_profile())
        tuning(desktop, base + f" icc = {profile}\n", "icc profile")
