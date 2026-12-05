"""Synthetic RGB display profiles used by color flows and benchmarks."""

import struct

# Display P3 colorants adapted to D50 (ICC PCS), one XYZ per primary.
P3 = [(0.5151, 0.2412, -0.0011), (0.2920, 0.6922, 0.0419), (0.1571, 0.0666, 0.7841)]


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
