"""The banner is a GPU overlay (`render/gpu/banner.rs`): same look in SDR and HDR, no CPU frame.

A config error shows a persistent banner; the HDR frame decoded back must equal the SDR
frame with the banner in it (the light pass converts the banner with the scene); fixing the
config removes it again in both modes. Shots of both modes go to `--captures DIR`.
"""

import os
import time
from pathlib import Path

import captures
from hdr_decode import TOLERANCE, compare, largest, summary
from hdr_identity import settled, shoot
from hdr_parity import fixture, hdr_config
from visuals import config_edit, deadline, wm_event

# Opaque `banner-background` of the default theme (libs/services/config/src/theme.rs).
BACKGROUND = (0x1E, 0x21, 0x28)
ERROR_RELOAD = rb'result="error" .*msg=configuration reload finished'
RULES = (("config", r".*config:\d+:\d+: This line needs.*", "the config error the banner reports"),)


def banner_pixels(frame):
    """Pixels of the banner background in the top third, where the banner sits."""
    data, count = frame.data, 0

    for y in range(0, frame.height // 3):
        row = data[y * frame.width * 3 : (y + 1) * frame.width * 3]
        count += row.count(bytes(BACKGROUND))

    return count


def write_config(desktop, text):
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    edited = config.with_suffix(".journey")
    edited.write_text(text)
    started = time.monotonic_ns()
    os.replace(edited, config)

    return config, started


def broken(text):
    return text + "\nthis is not a config line @@@\n"


def hdr_banner(desktop):
    desktop.step(
        "a config error banner shows in SDR and its HDR frame decodes to it",
        rules=RULES,
    )
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    original = config.read_text()
    modes = {"sdr": hdr_config(hdr=False), "hdr": hdr_config(hdr=True)}

    with fixture(desktop):
        clear = shoot(desktop, modes["sdr"])
        assert banner_pixels(clear) < 100, "banner pixels before any error"
        frames = {}

        for mode in ("sdr", "hdr"):
            with config_edit(desktop, modes[mode]):
                good = config.read_text()
                _, started = write_config(desktop, broken(good))

                with deadline("config error was not reported", 10):
                    wm_event(desktop, ERROR_RELOAD, started)

                frames[mode] = settled(desktop)
                shown = banner_pixels(frames[mode])
                assert shown > 2000 or mode == "hdr", f"{mode}: no banner on screen ({shown})"

                desktop.step(f"{mode}: fixing the config removes the banner", rules=RULES)
                _, started = write_config(desktop, good)

                with deadline("config fix was not applied", 10):
                    wm_event(desktop, rb'result="ok" .*msg=configuration reload finished', started)

                after = settled(desktop)
                assert banner_pixels(after) < 100, f"{mode}: banner still shown after the fix"

        # Default `sdr-gamut = srgb` (f523456): SDR content is shown as sRGB, not panel-native.
        histogram, worst, box = compare(frames["hdr"], frames["sdr"], False)
        assert largest(histogram) <= TOLERANCE, (
            f"HDR banner frame differs from SDR: {summary(histogram)} box {box} worst {worst[:2]}"
        )

        for mode, frame in frames.items():
            # HDR shots hold PQ codes (high byte), so they look flat; the identity check
            # above is the proof that they decode to the SDR look.
            captures.capture(frame, f"banner-{mode}")

        config.write_text(original)
