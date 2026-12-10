"""`hdr-monitor`: monitor identity, per-monitor state files and the white precedence.

On the headless HDR fixture: a reload resolves the white as config > state > EDID > default
from `$XDG_STATE_HOME/stilra/monitors/<id>`; a corrupt state file is ignored with one log line.
The state file is written here directly, as the brightness keys write it.
"""

import hashlib
from pathlib import Path

from hdr_report import field, report
from hdr_sdr_match import edid
from visuals import config_edit

ID = "STL-0000-WM-1"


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
    desktop.step("monitor identity and per-monitor state: state is read, config wins")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    state = Path(desktop.env["XDG_STATE_HOME"]) / "stilra/monitors" / ID
    (config / "fixture.edid").write_bytes(edid())
    state.unlink(missing_ok=True)

    try:
        text = reload(desktop)
        assert field(text, "monitor-id") == ID, text
        assert field(text, "state-file") == f"{state} (absent)", text
        assert field(text, "state") == "", text
        assert field(text, "white-chain") == "config=- state=- edid=400 default=200", text
        assert field(text, "white") == "400 nits (source edid)", text

        before = digest(config)
        state.parent.mkdir(parents=True, exist_ok=True)
        state.write_text("white = 250\ngamut = native\n")

        text = reload(desktop)
        assert field(text, "state-file") == str(state), text
        assert field(text, "state") == "white = 250; gamut = native", text
        assert field(text, "white-chain") == "config=- state=250 edid=400 default=200", text
        assert field(text, "white") == "250 nits (source state)", text
        assert field(text, "gamut").startswith("native"), text

        text = reload(desktop, 300)
        assert field(text, "white") == "300 nits (source config)", text
        assert field(text, "state") == "white = 250; gamut = native", text

        state.write_text("white = 250\ngamut = srgb\n")
        # The default gamut is native; a state `srgb` does not select sRGB.
        assert field(reload(desktop), "gamut") == "native"
        assert digest(config) == before, "a reload rewrote the config"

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
