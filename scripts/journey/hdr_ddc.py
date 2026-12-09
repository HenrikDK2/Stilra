"""`hdr-ddc`: the monitor's DDC brightness is a note, never an SDR white source (as KWin).

The headless fixture answers DDC from `fixture.ddc` after a short delay (the real read is
`Pending` first). A Samsung G9 EDID (table row 60..350 nits) with a 40 % reply resolves
60 + 0.4 x 290 = 176 nits in the report note only: the white stays the EDID tier's 400, no
state is written. A stored state white still wins. A DDC timeout is logged once.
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


def hdr_ddc(desktop):
    desktop.step("DDC 40 % is a note only: the white stays the EDID value, nothing is stored")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/monitors" / ID
    (config / "fixture.edid").write_bytes(g9_edid())
    (config / "fixture.ddc").write_text("40 100\n")
    state.unlink(missing_ok=True)

    try:
        for reply, nits in (("40 100", 176), ("90 100", 321)):
            (config / "fixture.ddc").write_text(reply + "\n")

            with config_edit(desktop, lambda c: c + "\noutput WM-1 {\n hdr = yes\n}\n"):
                time.sleep(1.5)
                assert whites(desktop) == (400, "edid"), whites(desktop)
                text = report(desktop)

            table = "Samsung Odyssey G9 C49G95T 60..350"
            chain = f"ddc {reply.replace(' ', '/')}, table {table} -> {nits} nits"
            assert field(text, "ddc") == chain, text
            assert field(text, "white") == "400 nits (source edid)", text
            assert not EASED.search(log(desktop)), "the white must not ease to the DDC value"
            assert not state.exists(), "a DDC reading must not write a state white"

        desktop.step("a stored state white wins")
        state.parent.mkdir(parents=True, exist_ok=True)
        state.write_text("white = 176\n")

        with config_edit(desktop, lambda c: c + "\noutput WM-1 {\n hdr = yes\n}\n"):
            time.sleep(1.0)
            assert whites(desktop) == (176, "state"), whites(desktop)
            text = report(desktop)

        assert field(text, "white-chain") == "config=- state=176 ddc=321 edid=400 default=200", text
        desktop.step(
            "DDC timeout: the next tier stays, logged once",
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
