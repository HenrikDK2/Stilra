"""`hdr-metadata`: the config values load and `stilra hdr` keeps only the mode control.

The headless fixture has no KMS connector, so the committed InfoFrame bytes are decoded in the
`hdr_tests` unit tests. Here every `hdr-metadata` value (`average`, `content`, `none`) keeps the
output in HDR, an invalid one is a config error, `stilra hdr` offers only on|auto|off|toggle and
status, and no `stilra hdr` call rewrites the config.
"""

import hashlib
import re
import subprocess
from pathlib import Path

from hdr_parity import fixture, hdr_config
from visuals import config_edit

REMOVED = (
    ["metadata", "none"],
    ["white", "250"],
    ["gamut", "srgb"],
    ["report"],
    ["ab"],
    ["compare"],
    ["status", "--verbose"],
    ["on", "--verbose"],
)


def hdr_metadata(desktop):
    desktop.step("hdr-metadata values keep HDR; stilra hdr has only the mode control")
    config = Path(desktop.env["XDG_CONFIG_HOME"]) / "stilra"

    def digest():
        return [
            hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(config.rglob("*"))
            if path.is_file()
        ]

    def hdr(*args):
        return subprocess.run(
            ["stilra", "hdr", *args],
            env=desktop.env,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def tuned(mode):
        def edit(text):
            text = hdr_config(hdr=True)(text)

            return re.sub(r"(?m)^output \{", f"output {{\n hdr-metadata = {mode}", text, count=1)

        return edit

    with fixture(desktop):
        for mode in ("average", "content", "none"):
            with config_edit(desktop, tuned(mode)):
                assert "mode=HDR" in hdr("status").stdout, (mode, hdr("status"))

        with config_edit(desktop, hdr_config(hdr=True)):
            before = digest()

            for words in REMOVED:
                refused = hdr(*words)
                assert refused.returncode != 0, (words, refused)
                assert "usage" in refused.stderr, (words, refused)

            for word in ("auto", "on", "off", "toggle"):
                assert hdr(word).returncode == 0, (word, hdr(word))

            assert digest() == before, "a runtime mode switch rewrote the config"
