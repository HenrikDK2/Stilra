"""HDR content path: PQ clients keep their absolute luminance, only they exceed SDR white.

The bench PQ client paints a 100-nit (code 520) and a 1000-nit (code 769) patch: they reach
the frame as those PQ codes whatever SDR white is, SDR windows beside them keep the SDR white
codes, and with no PQ client no pixel exceeds SDR white. The preferred image description
reports the current SDR white as reference white and is re-sent when the white changes.
"""

import re
import subprocess

from apps import application
from hdr_parity import fixture, flow_client, hdr_config, wait_for
from hdr_sdr_match import WHITE, pq_code
from visuals import config_edit, deadline

PATCH = (520, 769)  # 100 and 1000 nits
RANK = 1.0  # code tolerance for passthrough
PIPES = dict(stdout=subprocess.PIPE, text=True, bufsize=1)


def brightest(frame):
    return max(
        max(frame.pixel(x, y)) for y in range(0, frame.height, 8) for x in range(0, frame.width, 8)
    )


def patches(desktop):
    desktop.step("100 and 1000 nit PQ patches keep their codes at SDR white 400 and 200")
    flow = flow_client(desktop)
    codes = [(c,) * 3 for c in PATCH]

    for extra in ("", " reference-white = 200\n"):
        with config_edit(desktop, hdr_config(hdr=True, extra=extra)):
            with application(desktop, [flow, "color-levels", *map(str, PATCH)]):
                wait_for(desktop, *codes, what=f"PQ patches with white {extra.strip() or WHITE}")


def sdr_over_hdr(desktop):
    desktop.step("SDR white keeps its code beside a 1000 nit patch and is the top alone")
    flow = flow_client(desktop)
    white = (pq_code(WHITE),) * 3
    swatch = [flow, "color-swatch-none", "255", "255", "255"]

    with config_edit(desktop, hdr_config(hdr=True)):
        with application(desktop, swatch):
            wait_for(desktop, white, what="SDR white window")
            top = brightest(desktop.until_frame(lambda _: True))
            assert top <= white[0] + RANK, f"SDR-only frame exceeds SDR white: {top} > {white[0]}"

        hdr = [flow, "color-levels", *map(str, PATCH)]

        with application(desktop, swatch), application(desktop, hdr):
            wait_for(desktop, white, (PATCH[1],) * 3, what="SDR white beside a 1000 nit patch")


def preferred_lines(client):
    """The next `preferred` line as (min, max, ref)."""
    with deadline("preferred description never reported", 10):
        while line := client.stdout.readline():
            if line.startswith("preferred "):
                words = dict(word.split("=") for word in line.split()[1:])

                return tuple(int(words[key]) for key in ("min", "max", "ref"))

    raise AssertionError("color-preferred exited")


def preferred(desktop):
    desktop.step("preferred description: reference white is the SDR white, re-sent on change")
    flow = flow_client(desktop)

    with config_edit(desktop, hdr_config(hdr=True)):
        with application(desktop, [flow, "color-preferred"], **PIPES) as client:
            low, peak, white = preferred_lines(client)
            assert white == round(WHITE), f"reference white {white}, SDR white {WHITE}"
            assert peak > white and low < white * 10000, (low, peak, white)

            def brighter(text):
                # The nested edit replaces the HDR block the outer edit added.
                return hdr_config(hdr=True, extra=" reference-white = 250\n")(
                    re.sub(r"(?ms)\noutput WM-1 \{.*?^\}\n", "", text)
                )

            with config_edit(desktop, brighter):
                got = preferred_lines(client)
                assert got[2] == 250, f"white change not re-sent: {got}"
                assert got[:2] == (low, peak), f"panel peak/min changed with white: {got}"


def hdr_content(desktop):
    with fixture(desktop):
        preferred(desktop)
        patches(desktop)
        sdr_over_hdr(desktop)
