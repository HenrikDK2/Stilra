"""`stilra hdr metadata` and the scripted `stilra hdr compare` metadata variants (`hdr-metadata`).

The headless fixture has no KMS connector: the runtime mode is recorded and shown in
`status --verbose` and `report`, nothing is committed (the committed InfoFrame bytes of the
three variants are decoded in the `hdr_tests::variants` unit tests). The compare run
uses a stub card that answers `done` at once, so the whole sequence, the report and the
restore are exercised without a person.
"""

import hashlib
import stat
import subprocess
import tempfile
from pathlib import Path

from hdr_parity import fixture, hdr_config
from visuals import config_edit

VARIANTS = [
    "sdr",
    "hdr-white100",
    "hdr-white100-none",
    "hdr-white100-capped",
    "hdr-white75",
    "hdr-white50",
]

CARD = """#!/bin/sh
echo "settle 6"
echo "answer first-visible-bar 3"
echo "done"
"""


def hdr_metadata(desktop):
    desktop.step("stilra hdr metadata cycles the variants at runtime; compare runs them all")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"

    def digest():
        return [
            hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(config.rglob("*"))
            if path.is_file()
        ]

    def hdr(*args, env=None, timeout=60):
        return subprocess.run(
            ["stilra", "hdr", *args],
            env=env or desktop.env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )

    with fixture(desktop):
        with config_edit(desktop, hdr_config(hdr=True)):
            before = digest()
            assert "mode=HDR" in hdr("status").stdout, hdr("status")

            for bad in (["metadata"], ["metadata", "loud"], ["metadata", "none", "--persist"]):
                refused = hdr(*bad)
                assert refused.returncode != 0, (bad, refused)

            for mode in ("capped", "none", "content"):
                done = hdr("metadata", mode)
                assert done.returncode == 0, done
                assert f"infoframe: {mode}" in done.stdout, done.stdout
                verbose = hdr("status", "--verbose").stdout
                assert f"infoframe runtime={mode}" in verbose, verbose
                report = hdr("report").stdout
                shown = "Average" if mode == "content" else f"(runtime: {mode})"
                assert shown in report, report

            assert digest() == before, "a runtime metadata variant rewrote the config"
            compare(desktop, hdr)
            assert digest() == before


def compare(desktop, hdr):
    with tempfile.TemporaryDirectory() as scratch:
        card = Path(scratch) / "card"
        card.write_text(CARD)
        card.chmod(card.stat().st_mode | stat.S_IXUSR)
        state = Path(scratch) / "state"
        env = {**desktop.env, "STILRA_CALIBRATE": str(card), "XDG_STATE_HOME": str(state)}
        start = hdr("status").stdout
        ran = hdr("compare", env=env, timeout=300)
        assert ran.returncode == 0, ran
        [report] = (state / "stilra").glob("hdr-compare-*.txt")
        text = report.read_text()

        for variant in VARIANTS:
            assert f"variant={variant} " in text, (variant, text)

        for mode in ("content", "none", "capped"):
            assert f"infoframe runtime={mode}" in text or f"metadata={mode}" in text, text

        assert text.count("card done") == len(VARIANTS), text
        assert "variant=sdr infoframe none (SDR)" in text, text

        def mode(text):  # the runtime override and white source stay by design
            return text.split(" (source")[0]

        restored = mode(hdr("status").stdout)
        assert restored == mode(start), "compare did not restore the starting mode"
        assert "infoframe runtime=content" in hdr("status", "--verbose").stdout
