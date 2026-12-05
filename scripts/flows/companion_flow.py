"""Panel and wallpaper companion flows driven through the wm config."""

import os
import re
import shutil
import tempfile
from pathlib import Path
from flow_session import BIN, line, session


def default_companions():
    """Panel and wallpaper start with the config installed by wm."""
    with tempfile.TemporaryDirectory() as directory:
        wm = Path(directory) / "wm"
        shutil.copyfile(BIN / "wm", wm)
        wm.chmod(0o755)
        hold = wm.with_name("hold")
        os.mkfifo(hold)

        for name in ("panel", "wallpaper"):
            stub = wm.with_name(name)
            stub.write_text(
                f'#!/bin/sh\necho "{name} started $*" >&2\nexec cat "$COMPANION_FIFO"\n'
            )
            stub.chmod(0o755)

        env = {"WM_TEST_COMPANIONS": None, "HOME": directory, "COMPANION_FIFO": str(hold)}

        with session(wm=wm, env=env) as s:
            config = s.path / "config/stilra/config"
            assert config.is_file()
            suffix = b" started --config " + re.escape(os.fsencode(config)) + b"$"
            pending = {name + suffix for name in (b"panel", b"wallpaper")}

            for row in s.wm.stderr:
                pending = {p for p in pending if not re.search(p, row)}

                if not pending:
                    break

            assert not pending
            s.finish()


def panel_config():
    config = "panel {\n font = Noto Sans\n}\ntheme {\n accent = #12345678 # accent\n}\n"

    with tempfile.TemporaryDirectory() as directory:
        wm = Path(directory) / "wm"
        shutil.copyfile(BIN / "wm", wm)
        wm.chmod(0o755)
        stub = wm.with_name("panel")
        hold = wm.with_name("hold")
        os.mkfifo(hold)
        stub.write_text('#!/bin/sh\necho "panel $$ $*" >&2\nexec cat "$PANEL_TEST_FIFO"\n')
        stub.chmod(0o755)

        env = {"PANEL_TEST_FIFO": str(hold)}

        with session(wm=wm, config=config, env=env) as s:
            path = s.path / "config/stilra/config"
            pattern = rb"panel (\d+) --config " + re.escape(os.fsencode(path)) + b"$"
            pid = next(int(match[1]) for row in s.wm.stderr if (match := re.search(pattern, row)))
            path.write_text(config.replace("Noto Sans", "Sans"))
            line(s.wm.stderr, b"config ok$")
            os.kill(pid, 0)
            path.write_text("panel = off\n")
            line(s.wm.stderr, b"config ok$")
            assert not Path(f"/proc/{pid}").exists()
            s.finish()

        # No panel setting: the panel starts by default, `enabled = no` stops it.
        env["WM_TEST_COMPANIONS"] = None

        with session(wm=wm, config="", env=env) as s:
            path = s.path / "config/stilra/config"
            pattern = rb"panel (\d+) --config " + re.escape(os.fsencode(path)) + b"$"
            pid = next(int(match[1]) for row in s.wm.stderr if (match := re.search(pattern, row)))
            path.write_text("panel {\n enabled = no\n}\n")
            line(s.wm.stderr, b"config ok$")
            assert not Path(f"/proc/{pid}").exists()
            s.finish()
