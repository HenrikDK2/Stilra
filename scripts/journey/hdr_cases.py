"""`stilra hdr` on a live session: status follows switches; the config stays untouched."""

import hashlib
import subprocess
from pathlib import Path


def switch(desktop):
    desktop.step("stilra hdr on/off/toggle/status switch at runtime without touching the config")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"
    files = sorted(path for path in config.rglob("*") if path.is_file())

    def digest():
        return [hashlib.sha256(path.read_bytes()).hexdigest() for path in files]

    before = digest()

    def hdr(*args):
        return subprocess.run(
            ["stilra", "hdr", *args], env=desktop.env, capture_output=True, text=True, timeout=30
        )

    status = hdr("status")
    assert status.returncode == 0 and "mode=" in status.stdout, status
    unknown = hdr("on", "NO-SUCH-OUTPUT")
    assert unknown.returncode != 0 and "unknown output" in unknown.stderr, unknown
    assert hdr("status").stdout == status.stdout, "a rejected switch changed state"
    start = "mode=HDR" if "mode=HDR" in status.stdout else "mode=SDR"
    other = "mode=SDR" if start == "mode=HDR" else "mode=HDR"
    toggled = hdr("toggle")

    if toggled.returncode == 0:
        assert other in toggled.stdout and "override=runtime" in toggled.stdout, toggled
        assert other in hdr("status").stdout
        assert start in hdr("on" if start == "mode=HDR" else "off").stdout
    else:
        assert "not HDR-capable" in toggled.stderr, toggled
        assert hdr("status").stdout == status.stdout

    steady = hdr("status").stdout
    refused = hdr("white", "5")
    assert refused.returncode != 0 and "white needs NITS" in refused.stderr, refused
    unknown_white = hdr("white", "350", "NO-SUCH-OUTPUT")
    assert unknown_white.returncode != 0 and "unknown output" in unknown_white.stderr, unknown_white
    assert hdr("status").stdout == steady, "a refused white changed state"
    tuned = hdr("white", "350")
    assert tuned.returncode == 0, tuned
    assert "white=350 nits (source runtime)" in tuned.stdout, tuned
    assert "white=350 nits (source runtime)" in hdr("status").stdout
    toggled_again = hdr("toggle")

    if toggled_again.returncode == 0:
        assert "white=350 nits (source runtime)" in toggled_again.stdout, toggled_again
        assert hdr("toggle").returncode == 0

    assert digest() == before, "runtime switching rewrote the config"
