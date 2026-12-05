"""HDR outputs and HDR surfaces on Vulkan against the software reference (ADR 0003)."""

import subprocess as sp

from color_icc_flow import LUT_PATCHES, P3, apply, lut_profile, matrix_profile, reverse_profile
from color_tuning_flow import patch_surface, show_patch
from flow_session import HELPER, line, session


def patch_client(s, mode):
    # Benchmark sessions make the client draw large video content instead.
    env = {"WM_BENCH_COMPOSE": None}
    client = s.process([HELPER, f"color-patch-{mode}"], env=env, stdin=sp.PIPE, stderr=sp.PIPE)
    line(client.stderr, b"patch shown")


def copy(s):
    """A matching fullscreen ten-bit PQ image copies unchanged."""
    patch_client(s, "copy")
    frames = [s.frame()]
    s.send("Super+f")
    frames.append(s.frame())

    return frames


def direct(s):
    """Tone-mapped direct image, then a covering window forces the SDR fallback."""
    patch_client(s, "direct")
    frames = [s.frame()]
    s.client(80, "fixed")
    frames.append(s.frame())

    return frames


def over(s):
    """A translucent HDR image blends over the desktop in linear light."""
    patch_client(s, "alpha")

    return [s.frame()]


def red(s):
    show_patch(s, "255 0 0")

    return [s.frame()]


def white(s):
    show_patch(s, "255 255 255")

    return [s.frame()]


def icc(s):
    apply(s, s.path / "p3.icc", matrix_profile(P3))

    return red(s)


def icc_lut(s):
    profile = s.path / "lut.icc"
    apply(s, profile, lut_profile(P3, interaction=0.25))
    surface = patch_surface(s)
    outputs = []

    colors = LUT_PATCHES[::2]

    for color in colors:
        show_patch(s, color, surface)
        outputs.append(s.frame())

    apply(s, profile, reverse_profile())

    for color in colors:
        show_patch(s, color, surface)
        outputs.append(s.frame())

    return outputs


def blur(s):
    """A blurred translucent float over SDR content on the PQ output."""
    show_patch(s, "255 0 0")
    s.client(120, "float", "tool")

    return [s.frame()]


def output(peak=1000, extra=""):
    return f"output {{\n peak = {peak}\n{extra}}}\n"


BLUR = "app tool {\n opacity = 60%\n blur = 12\n}\n"

# Name: (--hdr, config, steps).
SCENARIOS = {
    "hdr-copy": ("on", output(), copy),
    "hdr-direct": ("on", output(600), direct),
    "hdr-over": ("on", output(), over),
    "hdr-sdr-output": ("off", output(), over),
    "hdr-blur": ("on", output() + BLUR, blur),
    "color-vivid": ("on", output(extra=" vividness = 70%\n"), red),
    "color-brightness": ("on", output(extra=" brightness = 50%\n"), white),
    "color-night": ("on", output(extra=" night-temperature = 3400\n"), white),
    "color-icc": ("on", "", icc),
    "color-lut-sdr": ("off", "", icc_lut),
    "color-lut-hdr": ("on", "", icc_lut),
}


def frames(name, opened):
    hdr, config, steps = SCENARIOS[name]

    with opened("--hdr", hdr, config=config) as s:
        taken = steps(s)
        paths = [row[2] for row in s.finish() if row[0] == "hdr-surface"]

    return taken, paths


def compare(name, vulkan_only):
    """Software and Vulkan frames agree within one code; the same HDR paths run."""
    # ADR 0003 allows two levels where blur rounds differently.
    tolerance = 2 if name == "hdr-blur" else 1
    reference, expected = frames(name, session)
    actual, paths = frames(name, vulkan_only)
    assert paths == expected, (name, paths, expected)

    for index, (a, b) in enumerate(zip(reference, actual, strict=True)):
        assert (a.width, a.height, a.maxval) == (b.width, b.height, b.maxval), (name, index)
        assert a.max_difference(b) <= tolerance, (name, index, a.max_difference(b))
