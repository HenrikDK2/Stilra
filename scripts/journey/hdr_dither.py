"""The test card's 256-step gradient shows no banding on an HDR output (`hdr-dither`).

SDR content converted to PQ is quantized to ten bits. Plain rounding leaves each flat gradient
step off its exact PQ value by up to half a code, the same way across the whole step: bands.
A static blue-noise dither (`encode.frag`, `SdrPqRows`) spreads that error, so the average of
any 4x4 block of a step reproduces the exact, unrounded PQ code. The check reads 4x4 blocks
inside every gradient step of `wm-calibrate card` in the frame, for both gamuts and both
renderers, and requires every channel's block mean within `LIMIT` codes of the ideal value
(rounding alone misses it by up to 0.5). The card is shown twice; both frames must be
byte-identical: the pattern is static, so idle frames and damage tracking are unaffected.
"""

import subprocess

from apps import application
from hdr_card import across, layout
from hdr_decode import matrix
from hdr_parity import fixture, hdr_config
from hdr_sdr_match import WHITE, apply
from visuals import config_edit, deadline

BLOCK = 4
# Rows of blocks read in every step, starting two pixels below its top edge.
BLOCK_ROWS = 6
# Mean-code error allowed for a 4x4 block; aligned blocks of the blue-noise tile stay under 0.2.
LIMIT = 0.3
MIN_STEP_WIDTH = BLOCK + 2


def pq_exact(nits):
    """Unrounded PQ signal times 1023."""
    m1, m2 = 2610 / 16384, 2523 / 4096 * 128
    c1, c2, c3 = 3424 / 4096, 2413 / 4096 * 32, 2392 / 4096 * 32
    power = (max(nits, 0.0) / 10000) ** m1

    return 1023 * ((c1 + c2 * power) / (1 + c3 * power)) ** m2


def ideal(rgb, native):
    """Exact PQ codes of an sRGB code triple, the way the compositor converts it."""
    light = [(value / 255) ** 2.2 for value in rgb]

    return [pq_exact(WHITE * value) for value in apply(matrix(native), light)]


def worst_block(frame, steps, width, native):
    """`(error, step, channel, mean, want)` of the block mean farthest from its ideal code."""
    worst = (0.0, "", 0, 0.0, 0.0)

    for name, x, y, w, h, rgb in steps:
        assert w >= MIN_STEP_WIDTH and h >= BLOCK + 2 + BLOCK * BLOCK_ROWS, (name, w, h)
        want = ideal(rgb, native)
        columns = [across(frame, x + 1 + index, width) for index in range(BLOCK)]

        for top in range(y + 2, y + 2 + BLOCK * BLOCK_ROWS, BLOCK):
            pixels = [frame.pixel(column, top + row) for row in range(BLOCK) for column in columns]

            for channel in range(3):
                mean = sum(pixel[channel] for pixel in pixels) / len(pixels)
                error = abs(mean - want[channel])

                if error > worst[0]:
                    worst = (error, name, channel, mean, want[channel])

    return worst


def card_frame(desktop, label, native):
    """The settled card frame; fails with the worst block when the gradient bands."""
    argv = ["wm-calibrate", "card", "--label", label, "--settle", "0", "--no-questions"]

    with application(desktop, argv, stdout=subprocess.PIPE, text=True) as card:
        with deadline("the card never painted", 20):
            size = card.stdout.readline().split()

        assert size[0] == "shown", size
        width, height = map(int, size[2].split("x"))
        solids, _ = layout(desktop, width, height)
        steps = [row for row in solids if row[0].startswith("grad")]
        assert len(steps) == 256, len(steps)
        last = []

        def smooth(frame):
            if frame.height != height or abs(frame.width - width) > 1 or frame.maxval != 1023:
                last[:] = [f"frame {frame.width}x{frame.height} maxval {frame.maxval}"]
                return False

            off, step, channel, mean, want = worst_block(frame, steps, width, native)
            last[:] = [
                f"worst block {step} channel {channel}: mean {mean:.3f}, ideal {want:.3f}, "
                f"off by {off:.3f} codes (limit {LIMIT})"
            ]

            return off <= LIMIT

        try:
            with deadline(f"{label}: the gradient never smoothed", 20):
                frame = desktop.until_frame(smooth)
        except AssertionError as error:
            raise AssertionError(f"{label}: {last[0]}") from error

        card.terminate()

    return frame, steps


def hdr_dither(desktop):
    desktop.step("test card gradient: 4x4 blocks match the exact PQ codes, frames repeat exactly")

    with fixture(desktop):
        for gamut in ("native", "srgb"):
            native = gamut == "native"

            with config_edit(desktop, hdr_config(hdr=True, extra=f" sdr-gamut = {gamut}\n")):
                first, steps = card_frame(desktop, f"HDR {gamut}", native)
                second, _ = card_frame(desktop, f"HDR {gamut} again", native)
                _, left, top, _, height = steps[0][:5]
                span = (left, top, steps[-1][1] + steps[-1][3] - left, height)

                # The label and clock of the card differ between runs; the gradient must not.
                assert first.crop(*span).data == second.crop(*span).data, (
                    f"{gamut}: identical input gave different gradient frames"
                )
