"""SDR content on an HDR output reproduces the panel's SDR mode (`sdr-gamut`)."""

import re
from pathlib import Path

from visuals import config_edit, deadline, replace_wallpaper

# Fixture panel: DCI-P3-like primaries, D65 white, 400 nit frame-average, 10-bit xy as in EDID.
PRIMARIES = ((0.680, 0.320), (0.265, 0.690), (0.150, 0.060), (0.3127, 0.3290))
FRAME_AVERAGE_CODE = 96  # 50 * 2^(96/32) = 400 nits
PEAK_CODE = 97
WHITE = 400.0
TOLERANCE = 1
GRAYS = (0, 13, 46, 128, 255)  # 0, .05, .18, .5, 1 of full scale
PRIMARY_SWATCHES = ((255, 0, 0), (0, 255, 0), (0, 0, 255))
BT2020 = ((0.708, 0.292), (0.170, 0.797), (0.131, 0.046), (0.3127, 0.3290))
SRGB = ((0.64, 0.33), (0.30, 0.60), (0.15, 0.06), (0.3127, 0.3290))


def quantize(point):
    return tuple(round(value * 1024) / 1024 for value in point)


def edid(primaries=PRIMARIES):
    base = bytearray(128)
    base[0:8] = bytes([0, 255, 255, 255, 255, 255, 255, 0])
    base[8:10] = bytes([0x4E, 0x8C])  # STL
    base[18], base[19] = 1, 4
    base[20] = 0xB5  # digital, 10 bits per color, DisplayPort
    base[21], base[22] = 60, 34
    codes = [round(value * 1024) for point in primaries for value in point]
    low = [0, 0]

    for index, code in enumerate(codes):
        base[27 + index] = code >> 2
        low[index // 4] |= (code & 3) << (6 - 2 * (index % 4))

    base[25], base[26] = low
    base[0x26:0x36] = bytes([1, 1] * 8)

    for slot in range(4):
        base[0x36 + 18 * slot + 3] = 0x10

    base[127] = -sum(base[:127]) & 255
    block = bytearray(128)
    block[0], block[1], block[2], block[3] = 0x02, 3, 4 + 7, 0
    block[4:11] = bytes([0xE0 | 6, 6, 0x05, 0x01, PEAK_CODE, FRAME_AVERAGE_CODE, 0])
    block[127] = -sum(block[:127]) & 255
    base[126] = 1
    base[127] = -sum(base[:127]) & 255

    return bytes(base + block)


def mul(left, right):
    return [
        [sum(left[row][k] * right[k][col] for k in range(3)) for col in range(3)]
        for row in range(3)
    ]


def invert(m):
    a, b, c = m[0]
    d, e, f = m[1]
    g, h, i = m[2]
    det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    cof = [
        [e * i - f * h, c * h - b * i, b * f - c * e],
        [f * g - d * i, a * i - c * g, c * d - a * f],
        [d * h - e * g, b * g - a * h, a * e - b * d],
    ]

    return [[value / det for value in row] for row in cof]


def apply(m, v):
    return [sum(m[row][k] * v[k] for k in range(3)) for row in range(3)]


def basis(primaries):
    xyz = [(x / y, 1.0, (1 - x - y) / y) for x, y in primaries]
    columns = [[xyz[col][row] for col in range(3)] for row in range(3)]
    scale = apply(invert(columns), xyz[3])

    return [[columns[row][col] * scale[col] for col in range(3)] for row in range(3)]


def pq_code(nits):
    m1, m2 = 2610 / 16384, 2523 / 4096 * 128
    c1, c2, c3 = 3424 / 4096, 2413 / 4096 * 32, 2392 / 4096 * 32
    y = max(nits, 0.0) / 10000
    power = y**m1

    return round(1023 * ((c1 + c2 * power) / (1 + c3 * power)) ** m2)


def expected(rgb, native):
    """PQ code triple of an sRGB code triple, the way the compositor converts it."""
    panel = [quantize(point) for point in PRIMARIES]
    source = basis(panel) if native else basis(SRGB)
    matrix = mul(invert(basis(BT2020)), source)

    if native:
        matrix = [[max(value, 0.0) for value in row] for row in matrix]
        matrix = [
            [v / sum(row) for v in row] if abs(sum(row) - 1) < 0.02 else row for row in matrix
        ]

    light = [(value / 255) ** 2.2 for value in rgb]

    return tuple(pq_code(WHITE * channel) for channel in apply(matrix, light))


def solid(color):
    red, green, blue = color

    return lambda config: replace_wallpaper(
        config, f"mode = solid\ncolor = #{red:02x}{green:02x}{blue:02x}"
    )


def shown(desktop, color, previous, native):
    """The frame pixel after the wallpaper turned `color`, checked against the transform."""
    want = expected(color, native)

    def settled(frame):
        samples = [
            frame.pixel(120, 120),
            frame.pixel(frame.width - 30, 30),
            frame.pixel(frame.width - 30, frame.height - 30),
        ]
        seen.append(samples[0])

        return (
            samples[0] == samples[1] == samples[2]
            and samples[0] != previous
            and all(abs(g - w) <= TOLERANCE for g, w in zip(samples[0], want))
        )

    seen = []
    mode = "native" if native else "srgb"

    try:
        with deadline("frame never matched", 8):
            frame = desktop.until_frame(settled)
    except AssertionError as error:
        raise AssertionError(f"{mode} SDR {color}: codes {seen[-1:]}, expected {want}") from error

    got = frame.pixel(120, 120)
    assert frame.maxval == 1023, frame.maxval

    return got


def sdr_match(desktop):
    desktop.step("SDR content on HDR: gray ramp and primaries follow sdr-gamut native and srgb")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    (config / "fixture.edid").write_bytes(edid())
    previous = None

    try:
        for native in (True, False):
            gamut = "native" if native else "srgb"

            def hdr_on(text, gamut=gamut):
                tuned = re.sub(r"(?m)^output \{", f"output {{\n sdr-gamut = {gamut}", text, count=1)

                return tuned + "\noutput WM-1 {\n hdr = yes\n}\n"

            with config_edit(desktop, hdr_on):
                for color in [(v, v, v) for v in GRAYS] + list(PRIMARY_SWATCHES):
                    with config_edit(desktop, solid(color)):
                        previous = shown(desktop, color, previous, native)

                status = desktop.run("stilra", "hdr", "status", "--verbose").decode()
                assert f"gamut={gamut}" in status, status
                assert "edid primaries" in status, status
                assert "white=400 nits (source edid)" in status, status

        assert expected((255, 0, 0), True) != expected((255, 0, 0), False)
    finally:
        (config / "fixture.edid").unlink(missing_ok=True)
