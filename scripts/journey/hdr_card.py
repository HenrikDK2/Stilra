"""The numbered test card shows identical logical content in SDR and HDR mode (`hdr-card`).

`wm-calibrate card` paints an untagged XRGB surface in physical pixels: its buffer is
the size the compositor reports to the card (fractional scale 1.15 with a viewport maps
it 1:1 to the output), so the one-pixel line patterns arrive unfiltered. Every region of
the card is read back analytically: SDR frames equal the card's codes, HDR frames equal
the compositor's PQ conversion of the same codes (`hdr_sdr_match.expected`), for the
native and the sRGB gamut, on both renderers.

`STILRA_CARD_SHOTS=DIR`, or an existing `.target/card-shots` in the sandbox, also writes the
SDR frame and the decoded HDR frames as PNGs.
"""

import os
import subprocess
from pathlib import Path

import captures
from apps import application
from hdr_parity import fixture, hdr_config, pq_nits
from hdr_sdr_match import (
    BT2020,
    PRIMARIES,
    SRGB,
    WHITE,
    TOLERANCE,
    apply,
    basis,
    invert,
    mul,
    quantize,
)
from hdr_sdr_match import expected as hdr_codes
from visuals import config_edit, deadline

SHOTS = "STILRA_CARD_SHOTS"
SANDBOX_SHOTS = Path("/workspace/.target/card-shots")
WHITE_RGB = (255, 255, 255)
BLACK_RGB = (0, 0, 0)


def layout(desktop, width, height):
    """`(solids, lines)` from `wm-calibrate card --dump-layout`."""
    text = subprocess.run(
        ["wm-calibrate", "card", "--dump-layout", str(width), str(height)],
        env=desktop.env,
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    solids, lines = [], []

    for row in text.splitlines():
        kind, name, *numbers = row.split()
        numbers = [int(number) for number in numbers]

        if kind == "rect":
            solids.append((name, *numbers[:4], tuple(numbers[4:7])))
        else:
            lines.append((name, *numbers[:5]))

    return solids, lines


def near(got, want, tolerance):
    return all(abs(g - w) <= tolerance for g, w in zip(got, want))


def across(frame, x, width):
    """Column of the frame under card column `x` when the buffer is one pixel wider."""
    return min(frame.width - 1, x * frame.width // width)


def mismatches(frame, solids, lines, convert, tolerance, width):
    """Regions whose centre, or whose pattern rows, differ from the analytic value."""
    bad = []

    for name, x, y, w, h, rgb in solids:
        got, want = frame.pixel(across(frame, x + w // 2, width), y + h // 2), convert(rgb)

        if not near(got, want, tolerance):
            bad.append(f"{name}: {got} != {want}")

    for name, x, y, w, h, period in lines:
        for row in range(h):
            want = convert(WHITE_RGB if row % period == 0 else BLACK_RGB)

            for column in (x + w // 4, x + w // 2, x + 3 * w // 4):
                got = frame.pixel(across(frame, column, width), y + row)

                if not near(got, want, tolerance):
                    bad.append(f"{name} row {row} (period {period}): {got} != {want}")
                    break

            if len(bad) > 8:
                return bad

    return bad


def decode(frame, native):
    """HDR frame back to SDR codes: PQ to nits, / white, inverse panel matrix, gamma 2.2."""
    source = basis([quantize(point) for point in PRIMARIES]) if native else basis(SRGB)
    inverse = invert(mul(invert(basis(BT2020)), source))
    pixels = bytearray()

    cache = {}

    for y in range(frame.height):
        for x in range(frame.width):
            code = frame.pixel(x, y)

            if code not in cache:
                rgb = apply(inverse, [pq_nits(value) / WHITE for value in code])
                cache[code] = bytes(
                    round(255 * min(max(value, 0.0), 1.0) ** (1 / 2.2)) for value in rgb
                )

            pixels += cache[code]

    return pixels


def shots_folder():
    return os.environ.get(SHOTS) or (SANDBOX_SHOTS if SANDBOX_SHOTS.is_dir() else None)


def save(frame, name, rows):
    folder = shots_folder()

    if not folder:
        return

    import sys

    sys.path.insert(0, str(Path(__file__).parents[1] / "fixtures"))
    from frame_pixels import rgb_png

    renderer = os.environ.get(captures.RENDERER, "renderer")
    path = Path(folder) / f"hdr-card-{renderer}-{name}.png"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(rgb_png(frame.width, frame.height, rows))


def check(desktop, label, convert, tolerance, maxval, name, decoder=None):
    argv = ["wm-calibrate", "card", "--label", label, "--settle", "0", "--no-questions"]

    with application(desktop, argv, stdout=subprocess.PIPE, text=True) as card:
        with deadline("the card never painted", 20):
            size = card.stdout.readline().split()

        assert size[0] == "shown", size
        width, height = map(int, size[2].split("x"))
        solids, lines = layout(desktop, width, height)
        assert len(solids) == 25 + 21 + 27 + 128 + 256 and len(lines) == 3, (
            len(solids),
            len(lines),
        )
        last = []

        def right(frame):
            # At scale 1.15 the buffer is round(logical x scale) wide: 1921 for 1920 pixels.
            # Rows (the line patterns) must be exact; columns may differ by one pixel.
            if frame.height != height or abs(frame.width - width) > 1 or frame.maxval != maxval:
                last[:] = [
                    f"frame {frame.width}x{frame.height} maxval {frame.maxval}, "
                    f"card {width}x{height}"
                ]
                return False

            last[:] = mismatches(frame, solids, lines, convert, tolerance, width)

            return not last

        try:
            with deadline(f"{label}: the card never matched", 20):
                frame = desktop.until_frame(right)
        except AssertionError as error:
            raise AssertionError(f"{label}: {last[:6]}") from error

        if shots_folder():
            flat = frame.data if decoder is None else decoder(frame)
            step = frame.width * 3
            save(frame, name, [bytes(flat[y * step : (y + 1) * step]) for y in range(frame.height)])

        card.terminate()


def card(desktop):
    desktop.step("test card: PLUGE, near-white, gamma patches, ramps, gradient; SDR and HDR modes")

    with fixture(desktop):
        with config_edit(desktop, hdr_config(hdr=False)):
            check(desktop, "SDR", lambda rgb: rgb, 0, 255, "sdr")

        for gamut in ("native", "srgb"):
            native = gamut == "native"
            extra = f" sdr-gamut = {gamut}\n"

            with config_edit(desktop, hdr_config(hdr=True, extra=extra)):
                check(
                    desktop,
                    f"HDR {gamut}",
                    lambda rgb, native=native: hdr_codes(rgb, native),
                    TOLERANCE,
                    1023,
                    f"hdr-{gamut}-decoded",
                    lambda frame, native=native: decode(frame, native),
                )
