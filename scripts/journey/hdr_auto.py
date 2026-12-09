"""`hdr = auto`: SDR signalling until a visible surface has HDR content.

HDR content is a surface whose image description is PQ, HLG or brighter than SDR (the bench PQ
client). The output enters HDR when one appears, stays for the 5 s hold after it is gone so a
brief gap does not flicker, then returns to SDR. SDR windows never engage it. `stilra hdr
on|auto|off` overrides the config at runtime and reports the mode and the reason.
"""

import hashlib
import subprocess
import time
from pathlib import Path

from apps import application
from hdr_parity import flow_client
from visuals import config_edit

HOLD = 5.0  # seconds; the compositor's hold time
SLACK = 1.5


def hdr(desktop, *args):
    return subprocess.run(
        ["stilra", "hdr", *args], env=desktop.env, capture_output=True, text=True, timeout=30
    )


def status(desktop):
    result = hdr(desktop, "status")
    assert result.returncode == 0, result

    return result.stdout


def wait_for_status(desktop, word, seconds, what):
    started = time.monotonic()

    while time.monotonic() - started < seconds:
        if word in status(desktop):
            return time.monotonic() - started

        time.sleep(0.1)

    raise AssertionError(f"{what}: never saw {word!r}, last status {status(desktop)!r}")


def stays(desktop, word, seconds, what):
    started = time.monotonic()

    while time.monotonic() - started < seconds:
        assert word in status(desktop), f"{what}: left {word!r}: {status(desktop)!r}"
        time.sleep(0.1)


def mode(name):
    return lambda text: text + f"\noutput WM-1 {{\n hdr = {name}\n}}\n"


def auto(desktop):
    desktop.step("hdr = auto: SDR, HDR while HDR content is visible, SDR after the hold")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra/config"
    flow = flow_client(desktop)
    pq = [flow, "color-levels", "520", "769"]
    sdr_window = [flow, "color-swatch-none", "255", "255", "255"]

    with config_edit(desktop, mode("auto")):
        written = hashlib.sha256(config.read_bytes()).hexdigest()
        idle = status(desktop)
        assert "mode=SDR" in idle, idle
        assert "hdr-mode=auto: sdr (no hdr content)" in idle, idle

        with application(desktop, sdr_window):
            stays(desktop, "hdr-mode=auto: sdr (no hdr content)", 2, "an SDR window")

        with application(desktop, pq):
            waited = wait_for_status(desktop, "mode=HDR", 10, "PQ client appeared")
            appeared = status(desktop)
            assert "hdr-mode=auto: hdr (hdr content visible)" in appeared, appeared
            assert waited < 5, f"engaging took {waited:.1f}s"
            stays(desktop, "mode=HDR", 2, "PQ client visible")

        gone = time.monotonic()
        held = status(desktop)
        assert "mode=HDR" in held and "holding" in held, f"no hold after the client left: {held}"
        waited = wait_for_status(desktop, "mode=SDR", HOLD + 6, "hold ended")
        elapsed = time.monotonic() - gone
        assert HOLD - SLACK <= elapsed <= HOLD + SLACK + 2, f"left HDR after {elapsed:.1f}s"
        assert "hdr-mode=auto: sdr (no hdr content)" in status(desktop), status(desktop)

        with application(desktop, pq):
            wait_for_status(desktop, "mode=HDR", 10, "PQ client again")

        # A gap shorter than the hold keeps HDR signalling: no switch, no flicker.
        with application(desktop, pq):
            stays(desktop, "mode=HDR", 1, "second PQ client")

        time.sleep(1.5)

        with application(desktop, pq):
            assert "mode=HDR" in status(desktop), status(desktop)
            stays(desktop, "mode=HDR", 1, "PQ client back inside the hold")

        wait_for_status(desktop, "mode=SDR", HOLD + 6, "hold after the last client")
        assert hashlib.sha256(config.read_bytes()).hexdigest() == written


def hdr_auto(desktop):
    auto(desktop)
    runtime(desktop)


def runtime(desktop):
    desktop.step("stilra hdr auto|on|off set the mode at runtime and status shows it")
    flow = flow_client(desktop)
    pq = [flow, "color-levels", "520", "769"]

    with config_edit(desktop, mode("off")):
        assert "hdr-mode=off" in status(desktop), status(desktop)

        with application(desktop, pq):
            stays(desktop, "mode=SDR", 2, "hdr = off with a PQ client")
            result = hdr(desktop, "auto")
            assert result.returncode == 0, result
            assert "hdr-mode=auto" in result.stdout, result
            wait_for_status(desktop, "mode=HDR", 10, "auto after runtime switch")
            result = hdr(desktop, "off")
            assert result.returncode == 0 and "mode=SDR" in result.stdout, result
            stays(desktop, "mode=SDR", 2, "runtime off with a PQ client")

        result = hdr(desktop, "on")
        assert result.returncode == 0 and "mode=HDR" in result.stdout, result
        assert "hdr-mode=on" in result.stdout and "override=runtime" in result.stdout, result
        stays(desktop, "mode=HDR", 7, "runtime on holds without content")

    invalid = hdr(desktop, "auto", "NO-SUCH-OUTPUT")
    assert invalid.returncode != 0 and "unknown output" in invalid.stderr, invalid
    assert hdr(desktop, "automatic").returncode != 0
