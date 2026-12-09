"""`stilra hdr report` on the headless HDR fixture, and the zips that carry it."""

import re
import sys
import subprocess
import tempfile
import zipfile
from pathlib import Path

from hdr_sdr_match import PRIMARIES, edid, quantize, sdr_match
from visuals import config_edit

REPO = Path(__file__).resolve().parents[2]


def report(desktop, *args):
    done = subprocess.run(
        ["stilra", "hdr", "report", *args],
        env=desktop.env,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert done.returncode == 0, done
    assert done.stderr == "", done.stderr

    return done.stdout


def field(text, name):
    match = re.search(rf"(?m)^{re.escape(name)}: (.*)$", text)
    assert match, f"{name} missing from report:\n{text}"

    return match.group(1)


def xy(point):
    return f"({point[0]:.4f},{point[1]:.4f})"


def check(text):
    raw = edid()
    red, green, blue, white = (quantize(p) for p in PRIMARIES)
    assert field(text, "pnp-id") == "STL"
    assert field(text, "product-code").startswith("0x0000")
    assert field(text, "serial") == "0"
    assert field(text, "name") == "-"
    assert field(text, "edid-source") == "fixture.edid"
    assert field(text, "edid-bytes") == str(len(raw))
    assert field(text, "edid-hex") == raw.hex()
    assert field(text, "hdr-block-raw") == "060501616000"
    assert field(text, "eotf-bits") == "0x05"
    assert field(text, "max-luminance-raw").startswith("97 ")
    assert field(text, "frame-average-raw").startswith("96 (400.")
    assert field(text, "min-luminance-raw").startswith("0 ")
    assert field(text, "colorimetry-bits") == "none"
    assert field(text, "displayid-luminance") == "none"
    assert field(text, "edid-primaries") == (f"R{xy(red)} G{xy(green)} B{xy(blue)} W{xy(white)}")
    assert field(text, "gamut-validation") == "ok"
    assert "kms: none" in text, text
    assert field(text, "infoframe-bytes").startswith("none")
    assert field(text, "framebuffer-format") == "-"
    assert field(text, "white") == "400 nits (source edid)"
    assert field(text, "gamut") == "native"
    assert field(text, "metadata-mode") == "Content"
    assert field(text, "decision") == "HDR"
    assert field(text, "fallback-reason") == "-"
    assert field(text, "ddc") == "unavailable (no KMS output)"


def zips(desktop, text):
    """The profile bundle and the crash bundle both carry hdr-report.txt."""
    sys.path.insert(0, str(REPO / "libs/support/profile"))
    from stilra_profile import bundle

    with tempfile.TemporaryDirectory() as scratch:
        scratch = Path(scratch)
        capture = scratch / "capture-abcdef"
        capture.mkdir()
        (capture / "capture.json").write_text('{"duration_ns": 1000000000}')
        path = bundle.bundle(capture, env=desktop.env, out_dir=scratch)

        with zipfile.ZipFile(path) as archive:
            assert field(archive.read("hdr-report.txt").decode(), "decision") == "HDR"

        home = scratch / "home"
        home.mkdir()
        env = {**desktop.env, "HOME": str(home), "STILRA_LOG_DIR": str(scratch / "logs")}
        (scratch / "logs").mkdir()
        subprocess.run(
            [str(REPO / "scripts/dev/stilra-crash-report"), "2026-01-01 00:00:00", "1"],
            env=env,
            capture_output=True,
            timeout=120,
            check=True,
        )
        [crash] = home.glob("stilra-crash-*.zip")

        with zipfile.ZipFile(crash) as archive:
            assert field(archive.read("hdr-report.txt").decode(), "edid-hex") == edid().hex()


def hdr_report(desktop):
    desktop.step("stilra hdr report shows every diagnostics field on the HDR fixture")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    (config / "fixture.edid").write_bytes(edid())

    def hdr_on(text):
        return text + "\noutput WM-1 {\n hdr = yes\n}\n"

    try:
        with config_edit(desktop, hdr_on):
            text = report(desktop)
            check(text)
            assert report(desktop, "WM-1") == text
            status = desktop.run("stilra", "hdr", "status", "--verbose").decode()
            assert "edid primaries" in status, status
            zips(desktop, text)
    finally:
        (config / "fixture.edid").unlink(missing_ok=True)


def sdr_match_case(desktop):
    """The `hdr-sdr-match` case: SDR parity, then the report of the same fixture."""
    sdr_match(desktop)
    hdr_report(desktop)
