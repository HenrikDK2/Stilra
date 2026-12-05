"""Flows for the wm side of the `files` file manager contract: config block and spawn action."""

import os
import re
import tempfile
from pathlib import Path

from flow_session import HELPER, line, session
from layout_flow import FOCUS

# The design's full `files` block: nested blocks, quoted values, comments and
# key = value lines that would be errors anywhere else in the wm config.
FILES_BLOCK = """files {
    theme           = inherit    # inherit | light | dark
    view            = list
    sort            = modified desc
    thumbnail-max   = 64MB
    terminal        = "foot --title \\"Files # here\\""
    archiver        = bsdtar
    compress-level {
        zip = 6
        xz  = 6
    }
    devices {
        hide           = /boot /efi
        show-unmounted = yes
        nested { }
    }
    keys {
        Ctrl+Alt+T = terminal
        Ctrl+D     = none
    }
}
"""


def files_config():
    # A setting after the block proves parsing resumes at the top level.
    config = FILES_BLOCK + f"terminal = {HELPER} 95\n"

    with session(config="") as s:
        (s.path / "config/stilra/config").write_text(config)
        line(s.wm.stderr, b"^config ok$")
        s.send("Super+Return")
        line(s.wm.stderr, b"entered")
        s.pixels((0, 0, FOCUS), (16, 16, 95))
        trace = s.finish()
        assert ["config", "error"] not in trace


def spawn():
    with tempfile.TemporaryDirectory(prefix="wm-spawn-") as directory:
        # A stand-in `files` on PATH serves the default Mod+E binding.
        stub = Path(directory) / "files"
        stub.write_text(f'#!/bin/sh\nexec "{HELPER}" 63 --app-id files\n')
        stub.chmod(0o755)
        config = f"""keybinds {{
    Mod+B = spawn "{HELPER}" 95 --app-id "spawned app"
    Mod+M = spawn missing-spawn-test --flag
}}
"""
        path = f"{directory}:{os.environ['PATH']}"

        with session(config=config, env={"PATH": path}) as s:
            s.send("Super+E")
            line(s.wm.stderr, b"entered")
            s.pixels((16, 16, 63))
            s.send("Super+B")
            line(s.wm.stderr, b"entered")
            s.pixels((16, 16, 95))
            s.send("Super+M")
            config_path = s.path / "config/stilra/config"
            notice = (
                "'missing-spawn-test' was not found. "
                f"Install it or change its spawn binding in {config_path}."
            )
            line(s.wm.stderr, re.escape(notice.encode()))
            trace = s.finish()
            spawned = [event for event in trace if event[0] == "spawn"]
            assert len(spawned) == 2, spawned
            assert trace.count(["action", "spawn"]) == 3, trace
