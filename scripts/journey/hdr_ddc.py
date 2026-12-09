"""`hdr-ddc`: SDR white from the monitor's DDC brightness through the luminance model.

The headless fixture answers DDC from `fixture.ddc` after a short delay (the real read is
`Pending` first). A Samsung G9 EDID (table row 60..350 nits) with a 40 % reply resolves
60 + 0.4 x 290 = 176 nits: the white eases from the EDID tier's 400 over 300 ms without a
jump, the value is stored once in the monitor state with its source, and a later session
reads the state without waiting for DDC. A DDC timeout keeps the next tier, logged once.
"""

import re
import time
from pathlib import Path

from hdr_report import field, report
from hdr_sdr_match import edid
from visuals import config_edit

ID = "SAM-0000-WM-1"
EASED = re.compile(r"SDR white eased (\d+) -> (\d+) nits in (\d+) ms")


def g9_edid():
    """The HDR fixture EDID as a Samsung C49G95T: manufacturer SAM, name descriptor."""
    raw = bytearray(edid())
    raw[8:10] = bytes([0x4C, 0x2D])
    raw[0x36 : 0x36 + 18] = bytes([0, 0, 0, 0xFC, 0]) + b"C49G95T\n     "
    raw[127] = -sum(raw[:127]) & 255

    return bytes(raw)


def whites(desktop):
    status = desktop.run("stilra", "hdr", "status", "--verbose").decode()
    match = re.search(r"(\d+) nits \(source (\w+)\)", status)
    assert match, status

    return int(match.group(1)), match.group(2)


def log(desktop):
    return desktop.log.read_text(errors="replace")


def eased(desktop, text):
    """White samples taken while a reload settles, until the ease line is logged."""
    samples = []

    with config_edit(desktop, lambda config: config + "\noutput WM-1 {\n hdr = yes\n}\n"):
        stop = time.monotonic() + 15

        while time.monotonic() < stop:
            samples.append(whites(desktop)[0])

            if EASED.search(log(desktop)[len(text) :]):
                break
        else:
            raise AssertionError(f"the white never eased: {samples}")

    return samples


def hdr_ddc(desktop):
    desktop.step("DDC 40 % on a table monitor resolves 176 nits and eases without a jump")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/monitors" / ID
    (config / "fixture.edid").write_bytes(g9_edid())
    (config / "fixture.ddc").write_text("40 100\n")
    state.unlink(missing_ok=True)

    try:
        before = log(desktop)
        samples = eased(desktop, before)
        [(start, end, took)] = [tuple(map(int, m.groups())) for m in EASED.finditer(log(desktop))]

        assert (start, end) == (400, 176), (start, end)
        assert 250 <= took <= 600, f"ease took {took} ms"
        assert samples == sorted(samples, reverse=True), f"white moved backwards: {samples}"
        assert all(a - b <= 224 for a, b in zip(samples, samples[1:])), samples
        assert any(176 < sample < 400 for sample in samples), f"no eased sample: {samples}"
        assert whites(desktop) == (176, "ddc") or whites(desktop) == (176, "state")

        body = state.read_text()
        assert "white = 176" in body, body
        assert "note = white 176 from ddc 40/100, table Samsung Odyssey G9 C49G95T" in body, body

        desktop.step("a stored state white wins afterwards; DDC no longer moves the white")
        (config / "fixture.ddc").write_text("90 100\n")

        with config_edit(desktop, lambda c: c + "\noutput WM-1 {\n hdr = yes\n}\n"):
            time.sleep(1.0)
            assert whites(desktop) == (176, "state"), whites(desktop)
            text = report(desktop)

        assert field(text, "monitor-id") == ID, text
        assert field(text, "white") == "176 nits (source state)", text
        chain = "ddc 90/100, table Samsung Odyssey G9 C49G95T 60..350 -> 321 nits"
        assert field(text, "ddc") == chain, text
        assert field(text, "white-chain") == "config=- state=176 ddc=321 edid=400 default=300", text

        desktop.step(
            "DDC timeout: next tier stays, logged once",
            rules=(("hdr", "DDC brightness unavailable .*", "A missing DDC reply is logged once"),),
        )
        state.unlink()
        (config / "fixture.ddc").write_text("timeout\n")

        for _ in range(2):
            with config_edit(desktop, lambda c: c + "\noutput WM-1 {\n hdr = yes\n}\n"):
                time.sleep(1.0)
                assert whites(desktop) == (400, "edid"), whites(desktop)
                text = report(desktop)

        assert log(desktop).count("DDC brightness unavailable (timeout)") == 1, log(desktop)
        assert field(text, "ddc") == "unavailable (timeout)", text
        assert not state.exists(), "a timeout must not write a state white"
    finally:
        state.unlink(missing_ok=True)
        (config / "fixture.edid").unlink(missing_ok=True)
        (config / "fixture.ddc").unlink(missing_ok=True)
