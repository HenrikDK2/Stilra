"""ICC display profiles on the headless PQ output: matrix and LUT profiles, bad files."""

import struct

from color_tuning_flow import PATCH, assert_codes, patch_surface, pq_code, reconfigure, show_patch
from flow_session import line, session

# Display P3 colorants adapted to D50 (ICC PCS), one XYZ per primary.
P3 = [(0.5151, 0.2412, -0.0011), (0.2920, 0.6922, 0.0419), (0.1571, 0.0666, 0.7841)]

# A display narrower than sRGB, so sRGB red cannot be shown.
NARROW = [(0.40, 0.22, 0.01), (0.30, 0.55, 0.10), (0.15, 0.06, 0.70)]

# sRGB red in Display P3 linear light, and the colorimetric BT.2020 result.
RED_IN_P3 = (0.8225, 0.0332, 0.0171)
RED_IN_2020 = (0.6274, 0.0691, 0.0164)
LUT_PATCHES = ("255 255 0", "210 200 30", "23 169 245", "124 3 117", "2 1 4", "254 249 250")


def assert_lut_patches(s, expected):
    """Compare output codes against the reference ICC conversion to one LSB."""
    surface = patch_surface(s)

    for color, reference in zip(LUT_PATCHES, expected, strict=True):
        show_patch(s, color, surface)
        actual = s.frame().pixel(*PATCH)
        assert all(abs(a - b) <= 1 for a, b in zip(actual, reference)), (color, actual, reference)


def fixed(values):
    return b"".join(struct.pack(">i", round(value * 65536)) for value in values)


def profile(tags):
    """A minimal RGB display profile with XYZ PCS holding `tags` (signature, bytes)."""
    body = b""
    table = struct.pack(">I", len(tags))
    offset = 128 + 4 + 12 * len(tags)

    for signature, data in tags:
        table += signature + struct.pack(">II", offset + len(body), len(data))
        body += data + b"\0" * (-len(data) % 4)

    header = bytearray(128)
    header[8] = 4
    header[12:16] = b"mntr"
    header[16:20] = b"RGB "
    header[20:24] = b"XYZ "
    header[36:40] = b"acsp"
    data = bytes(header) + table + body

    return struct.pack(">I", len(data)) + data[4:]


def xyz_tag(values):
    return b"XYZ \0\0\0\0" + fixed(values)


def matrix_profile(colorants):
    names = (b"rXYZ", b"gXYZ", b"bXYZ")

    return profile([(name, xyz_tag(xyz)) for name, xyz in zip(names, colorants)])


def lut_profile(colorants, interaction=0):
    """An `A2B0` mft2 table with a 2x2x2 CLUT holding the additive colorant sums."""
    ramp = struct.pack(">HH", 0, 65535) * 3
    nodes = b""

    for red in (0, 1):
        for green in (0, 1):
            for blue in (0, 1):
                on = (red, green, blue)
                xyz = [sum(c[i] * flag for c, flag in zip(colorants, on)) for i in range(3)]

                if red and green and not blue:
                    xyz[0] += interaction

                nodes += b"".join(struct.pack(">H", max(0, round(v * 32768))) for v in xyz)

    identity = fixed([1, 0, 0, 0, 1, 0, 0, 0, 1])
    table = b"mft2\0\0\0\0" + bytes([3, 3, 2, 0]) + identity + struct.pack(">HH", 2, 2)

    return profile([(b"A2B0", table + ramp + nodes + ramp)])


def reverse_profile():
    """A B2A0 mBA CLUT whose red output depends on PCS luminance and Z."""
    header = b"mBA \0\0\0\0" + bytes([3, 3, 0, 0]) + struct.pack(">5I", 0, 0, 0, 32, 0)
    clut = bytes([2, 2, 2] + [0] * 13 + [2, 0, 0, 0])
    nodes = b"".join(
        struct.pack(">3H", 65535 * y * (2 + z) // 3, 65535 * y, 65535 * y)
        for _x in (0, 1)
        for y in (0, 1)
        for z in (0, 1)
    )

    return profile([(b"B2A0", header + clut + nodes)])


def codes(rgb):
    return [pq_code(203 * value) for value in rgb]


def apply(s, path, data, log=None, tuning=""):
    path.write_bytes(data)
    (s.path / "config/stilra/config").write_text(f"output {{\n icc = {path}\n{tuning}}}\n")

    # wm logs a rejected profile before it reports the reload.
    if log:
        line(s.wm.stderr, log)

    line(s.wm.stderr, b"^config ok$")


def color_icc():
    with session("--hdr", "on", config="") as s:
        show_patch(s, "255 0 0")
        assert_codes(s.frame(), codes(RED_IN_2020))

        # Matrix profile: sRGB red re-expressed in the display primaries.
        apply(s, s.path / "p3.icc", matrix_profile(P3))
        assert_codes(s.frame(), codes(RED_IN_P3), tolerance=4)

        # The same display described by a LUT agrees (its table cannot hold negative Z).
        apply(s, s.path / "p3-lut.icc", lut_profile(P3))
        assert_codes(s.frame(), codes(RED_IN_P3), tolerance=8)

        # Unreadable and too narrow profiles are ignored with a log line.
        apply(s, s.path / "bad.icc", b"not a profile", b"^icc .*bad.icc: ")
        assert_codes(s.frame(), codes(RED_IN_2020))

        apply(s, s.path / "narrow.icc", matrix_profile(NARROW), b"does not cover sRGB")
        assert_codes(s.frame(), codes(RED_IN_2020))

        # Removing the key restores the colorimetric output; white stays white.
        reconfigure(s, "")
        assert_codes(s.frame(), codes(RED_IN_2020))
        s.finish()

    with session("--hdr", "on", config="") as s:
        apply(s, s.path / "p3.icc", matrix_profile(P3))
        show_patch(s, "255 255 255")
        assert_codes(s.frame(), [pq_code(203)] * 3, tolerance=2)

        show_patch(s, "210 200 30")
        path = s.path / "lut.icc"
        apply(s, path, lut_profile(P3), tuning=" peak = 203\n")
        additive = s.frame().pixel(*PATCH)
        apply(s, path, lut_profile(P3, interaction=0.25), tuning=" peak = 203\n")
        mixed = s.frame().pixel(*PATCH)
        assert mixed[0] + 8 < additive[0], (mixed, additive)

        apply(s, path, reverse_profile())
        red, green, blue = s.frame().pixel(*PATCH)
        assert 0 < red < green == blue, (red, green, blue)
        assert_lut_patches(
            s,
            [
                (203, 264, 264),
                (141, 189, 189),
                (98, 132, 132),
                (17, 26, 26),
                (0, 0, 0),
                (211, 267, 267),
            ],
        )
        s.finish()
