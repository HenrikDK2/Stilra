"""`hdr-monitor`: monitor identity, per-monitor state files and the white precedence.

On the headless HDR fixture: `--persist` writes `$XDG_STATE_HOME/stilra/monitors/<id>` and
never the config; a reload then resolves the white as config > state > (DDC) > EDID >
default; a corrupt state file is ignored with one log line. The DDC tier needs a monitor:
it is covered against recorded replies by the stilra-sys tests and by the unit test of
`resolve_white`; here the report says why there is no reading.
"""

import hashlib
import subprocess
from pathlib import Path

from hdr_report import field, report
from hdr_sdr_match import edid
from visuals import config_edit

ID = "STL-0000-WM-1"


def hdr(desktop, *args):
    done = subprocess.run(
        ["stilra", "hdr", *args], env=desktop.env, capture_output=True, text=True, timeout=30
    )
    assert done.returncode == 0, done

    return done.stdout


def digest(config):
    return [
        hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(config.rglob("*")) if p.is_file()
    ]


def reload(desktop, white=None):
    """A config reload: runtime overrides drop and the state file is read again."""

    def edit(text):
        text += "\noutput WM-1 {\n hdr = yes\n}\n"

        if white is None:
            return text

        if "\noutput {\n" in text:
            return text.replace("\noutput {\n", f"\noutput {{\n reference-white = {white}\n", 1)

        return text + f"output {{\n reference-white = {white}\n}}\n"

    with config_edit(desktop, edit):
        return report(desktop)


def warnings(desktop):
    return desktop.log.read_text(errors="replace").count("ignoring state")


def hdr_monitor(desktop):
    desktop.step("monitor identity and per-monitor state: persist writes state, config wins")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/monitors" / ID
    (config / "fixture.edid").write_bytes(edid())
    state.unlink(missing_ok=True)

    try:
        text = reload(desktop)
        assert field(text, "monitor-id") == ID, text
        assert field(text, "state-file") == f"{state} (absent)", text
        assert field(text, "state") == "", text
        assert field(text, "white-chain") == "config=- state=- ddc=- edid=400 default=300", text
        assert field(text, "white") == "400 nits (source edid)", text
        assert field(text, "ddc") == "unavailable (no KMS output)", text

        before = digest(config)
        saved = hdr(desktop, "white", "250", "--persist")
        assert str(state) in saved, saved
        assert hdr(desktop, "gamut", "srgb", "--persist").count(str(state)) == 1
        assert digest(config) == before, "--persist rewrote the config"
        assert state.read_text().splitlines()[1:] == ["white = 250", "gamut = srgb"], (
            state.read_text()
        )

        text = reload(desktop)
        assert field(text, "state-file") == str(state), text
        assert field(text, "state") == "white = 250; gamut = srgb", text
        assert field(text, "white-chain") == "config=- state=250 ddc=- edid=400 default=300", text
        assert field(text, "white") == "250 nits (source state)", text
        assert field(text, "gamut") == "srgb (state)", text

        text = reload(desktop, 300)
        assert field(text, "white") == "300 nits (source config)", text
        assert field(text, "state") == "white = 250; gamut = srgb", text

        assert hdr(desktop, "gamut", "native", "--persist").count(str(state)) == 1
        assert field(reload(desktop), "gamut") == "native"

        desktop.step(
            "ignore a corrupt monitor state file with one log line",
            rules=(("monitor", "ignoring state .*", "Corrupt state is ignored and logged once"),),
        )
        state.write_text("white = 250\ngarbage\n")
        base = warnings(desktop)
        text = reload(desktop)
        assert field(text, "white") == "400 nits (source edid)", text
        assert warnings(desktop) == base + 1, "a corrupt state file must log once"
        assert warnings(desktop) == (reload(desktop), warnings(desktop))[1], "logged again"

        state.unlink()
        assert field(reload(desktop), "white") == "400 nits (source edid)"
    finally:
        state.unlink(missing_ok=True)
        (config / "fixture.edid").unlink(missing_ok=True)
