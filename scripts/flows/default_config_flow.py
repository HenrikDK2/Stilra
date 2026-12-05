"""Default config installation, read-only validation and component block insertion."""

import os
from pathlib import Path
import subprocess as sp
import tempfile
import time

from flow_session import BIN, line, session
from layout_flow import FOCUS


def default_config_file():
    with tempfile.TemporaryDirectory(prefix="wm-default-config-") as directory:
        env = {"XDG_CONFIG_HOME": directory}
        config = Path(directory) / "stilra/config"
        check_env = dict(
            os.environ,
            **env,
            XDG_RUNTIME_DIR=directory,
            WM_PORTAL="",
            WM_TEST_COMPANIONS="off",
        )
        sp.run([BIN / "wm", "--check"], env=check_env, check=True)
        assert not config.parent.exists()
        missing = sp.run(
            [BIN / "wm", "--backend", "headless", "--config", config],
            env=check_env,
            capture_output=True,
            timeout=1,
        )
        assert missing.returncode != 0 and os.fsencode(config) in missing.stderr
        assert not config.parent.exists()

        with session(env=env) as current:
            started = time.monotonic_ns()
            defaults = sp.check_output([BIN / "wm", "--default-config"], env=current.env)
            assert config.read_bytes() == defaults
            sp.run([BIN / "wm", "--check-config", config], env=current.env, check=True)
            trace = current.path / "trace"
            assert not trace.exists()
            current.finish()
            stopped = time.monotonic_ns()
            rows = [entry.split(maxsplit=2) for entry in trace.read_text().splitlines()]
            stamps = [int(stamp) for stamp, _, _ in rows]
            assert stamps == sorted(stamps), rows
            exits = [int(stamp) for stamp, event, arg in rows if (event, arg) == ("action", "exit")]
            assert len(exits) == 1 and started <= exits[0] <= stopped, rows

        edited = defaults.replace(b"focus-follows-mouse = yes", b"focus-follows-mouse = no")
        assert edited != defaults
        config.write_bytes(edited)

        with session(env=env) as current:
            assert config.read_bytes() == edited
            first = None

            for _ in range(2):
                panel = current.process(
                    [BIN / "panel", "--config", config],
                    env={"WM_PANEL_MEASURE": "1"},
                    stderr=sp.PIPE,
                )
                line(panel.stderr, b"panel-frame-ready")
                source = config.read_bytes()
                assert source.startswith(edited)
                assert source.count(b"\npanel {") == 1

                if first is None:
                    first = source

                assert source == first
                panel.terminate()
                panel.wait()

            sp.run([BIN / "wm", "--check", config], env=current.env, check=True)
            current.finish()

        blocked = Path(directory) / "not-a-directory"
        blocked.touch()

        with session(env={"XDG_CONFIG_HOME": str(blocked)}) as current:
            line(current.wm.stderr, b"wm: could not create ")
            current.finish()
            assert b"could not create" not in current.wm.stderr.read()


def symlinked_config():
    with tempfile.TemporaryDirectory(prefix="wm-symlink-config-") as directory:
        root = Path(directory)
        config = root / "stilra/config"
        config.parent.mkdir()
        targets = [root / "old-config", root / "new-config"]

        for key, target in zip(["F1", "F2"], targets, strict=True):
            target.write_text(f"keybinds {{\n {key} = fullscreen\n}}\n")
            target.chmod(0o444)

        config.symlink_to(targets[0])

        with session(env={"XDG_CONFIG_HOME": directory}) as current:
            assert config.readlink() == targets[0]
            current.client(31, "listener", "editor")
            current.send("F1")
            current.pixels((0, 0, 31))
            current.send("F1")
            current.pixels((0, 0, FOCUS))
            panel = current.process(
                [BIN / "panel", "--config", config],
                env={"WM_PANEL_MEASURE": "1"},
                stderr=sp.PIPE,
            )
            line(panel.stderr, b"panel-frame-ready")
            panel.terminate()
            panel.wait()
            assert config.readlink() == targets[0]
            assert targets[0].read_text() == "keybinds {\n F1 = fullscreen\n}\n"
            replacement = config.with_suffix(".new")
            replacement.symlink_to(targets[1])
            replacement.replace(config)
            line(current.wm.stderr, b"^config ok$")
            current.send("F2")
            current.pixels((0, 0, 31))
            current.finish()
