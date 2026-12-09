"""`hdr-brightness`: panel brightness drives SDR white on an HDR output.

Monitors lock their own brightness in HDR mode, so the panel slider and keys (both send
`set_brightness`) move SDR white: `white = sdr_max x percent / 100`. The headless fixture is a
Samsung G9 EDID (table range 60..350) answering DDC 40 %, which is only a note: the white
starts at the EDID value, 400 nits. A drag eases the white (PQ codes of a white window
move monotonically, nothing jumps), the MaxFALL signal is raised once after the drag settles
and never during it, the
value is stored per monitor once, survives a reload, and the preferred image description
follows. In SDR mode the request keeps its old meaning and stores nothing.
"""

import re
import subprocess
import time
from pathlib import Path

from apps import application
from hdr_content import preferred_lines
from hdr_ddc import ID, g9_edid, log, whites
from hdr_parity import fixture, flow_client, hdr_config
from hdr_sdr_match import pq_code
from visuals import config_edit, deadline

PIPES = dict(stdin=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
SIGNAL = "MaxFALL signal"


def allowed(hdr):
    """HDR on or off, and the test client may send panel requests like the real panel."""

    def edit(text):
        control = "\napp flow-client {\n panel-control = allow\n}\n"

        return hdr_config(hdr=hdr)(text) + control

    return edit


def say(client, command):
    client.stdin.write(command + "\n")
    client.stdin.flush()

    while line := client.stderr.readline():
        if line.strip() == "synced":
            return

    raise AssertionError("panel-color exited")


def signals(desktop):
    return log(desktop).count(SIGNAL)


def code(desktop):
    frame = desktop.until_frame(lambda _: True)

    return max(
        max(frame.pixel(x, y))
        for y in range(0, frame.height, 48)
        for x in range(0, frame.width, 48)
    )


def drag(desktop, client, steps, want, monotonic=True):
    """Slider steps 50 ms apart: no signal while it moves, one after, codes monotonic."""
    before = signals(desktop)
    first = code(desktop)

    for percent in steps:
        say(client, f"b {percent}")
        time.sleep(0.05)

    assert signals(desktop) == before, "MaxFALL re-committed during the drag"
    samples = [first]

    with deadline("the brightness never settled", 15):
        while signals(desktop) == before:
            samples.append(code(desktop))

    down = steps[-1] < steps[0]
    sign = -1 if down else 1
    # The blue-noise dither moves a code by one.
    assert not monotonic or all(sign * (b - a) >= -1 for a, b in zip(samples, samples[1:])), samples
    assert signals(desktop) == before + 1, "MaxFALL must be signalled exactly once"
    assert re.search(rf"{SIGNAL} {want}\b", log(desktop)), (want, log(desktop)[-400:])
    settled = code(desktop)

    with deadline(f"the white window never reached code {pq_code(want)}: {settled}", 10):
        while abs(settled - pq_code(want)) > 1:
            settled = code(desktop)

    assert whites(desktop)[0] == want, whites(desktop)

    return samples


def hdr_brightness(desktop):
    desktop.step("slider and keys move SDR white in HDR; one MaxFALL signal; remembered")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/monitors" / ID
    flow = flow_client(desktop)
    swatch = [flow, "color-swatch-none", "255", "255", "255"]
    preferred = [flow, "color-preferred"]
    piped = dict(stdout=subprocess.PIPE, text=True, bufsize=1)

    with fixture(desktop):
        (config / "fixture.edid").write_bytes(g9_edid())
        (config / "fixture.ddc").write_text("40 100\n")
        state.unlink(missing_ok=True)

        try:
            with config_edit(desktop, allowed(True)):
                time.sleep(1.0)
                assert whites(desktop) == (400, "edid"), "DDC is no white source"

                with (
                    application(desktop, swatch),
                    application(desktop, [flow, "panel-color"], **PIPES) as panel,
                    application(desktop, preferred, **piped) as client,
                ):
                    say(panel, "s")
                    assert whites(desktop)[0] == 400
                    assert preferred_lines(client)[2] == 400

                    drag(desktop, panel, [60, 50], 175, monotonic=False)
                    up = drag(desktop, panel, [60, 70, 80, 90], 315)
                    assert len(set(up)) > 2, f"no eased samples: {up}"
                    body = state.read_text()
                    assert "white = 315" in body and "brightness = 90" in body, body

                    while preferred_lines(client)[2] != 315:
                        pass

                    drag(desktop, panel, [80, 60, 50], 175)
                    assert "brightness = 50" in state.read_text()
                    drag(desktop, panel, [90], 315)

                desktop.step("the value survives a reload and wins over DDC")
                (config / "fixture.ddc").write_text("10 100\n")

            with config_edit(desktop, allowed(True)):
                time.sleep(1.0)
                assert whites(desktop) == (315, "state"), whites(desktop)

            desktop.step("SDR mode: the request keeps its meaning and stores nothing")
            state.unlink()
            before = signals(desktop)

            with config_edit(desktop, allowed(False)):
                with (
                    application(desktop, swatch),
                    application(desktop, [flow, "panel-color"], **PIPES) as panel,
                ):
                    say(panel, "b 50")
                    time.sleep(1.5)
                    assert signals(desktop) == before, "SDR brightness must not signal MaxFALL"
                    assert not state.exists(), "SDR brightness must not write a state"
                    assert code(desktop) < 255
        finally:
            state.unlink(missing_ok=True)
            (config / "fixture.edid").unlink(missing_ok=True)
            (config / "fixture.ddc").unlink(missing_ok=True)
