"""Verify local logs without a system journal or a live Wayland session."""

import signal
import subprocess as sp

from files_app_flow import files_session
from flow_session import BIN, HELPER, line, lines_with_log, scratch, session


def files_delete_failure():
    def prepare(home):
        (home / "destination").mkdir()
        (home / "item.txt").write_text("cannot delete")

    with files_session(prepare=prepare) as (display, app, home, _):
        source = home / "item.txt"
        line(app.stderr, rb"files-listed n=2\b")
        line(app.stderr, b"files-ready")
        home.chmod(0o555)

        try:
            display.send("Down", "Down", "Shift+code111", "Tab", "Return")
            lines_with_log(
                app.stderr,
                rb'level=Warn .*category=action operation="delete" .*item\.txt".*errno=Some\(13\)',
                rb"files-op-error .*Permission denied",
            )
            assert source.exists()
        finally:
            home.chmod(0o755)

        display.finish()
        logs = (display.path / "state/stilra/logs/wm.log").read_text()
        assert any(
            "msg=first map" in record and 'role="toplevel"' in record
            for record in logs.splitlines()
        )


def _logs(root):
    return root / "state/stilra/logs"


def check_config_stderr():
    with scratch() as root:
        home = root / "home"
        home.mkdir()
        config = root / "config"
        config.write_text("colums = 1\n")
        command = [BIN / "wm", "--check-config", config]
        result = sp.run(command, env={"HOME": str(home)}, capture_output=True, timeout=2)
        assert result.returncode == 1
        assert b"'colums' is not a setting" in result.stderr, result.stderr
        assert not list((home / ".local/state").rglob("*"))

        log_dir = root / "logs"
        result = sp.run(
            command,
            env={"HOME": str(home), "STILRA_LOG_DIR": str(log_dir), "WM_TEST_LOG": "panic"},
            capture_output=True,
            timeout=2,
        )
        assert result.returncode != 0
        assert b"test logging panic" in result.stderr, result.stderr
        assert not log_dir.exists()


def crash():
    with scratch() as root:
        result = sp.run(
            [BIN / "wm", "--backend", "headless"],
            env={"XDG_STATE_HOME": str(root / "state"), "WM_TEST_LOG": "panic"},
            capture_output=True,
            timeout=2,
        )
        assert result.returncode != 0
        (report,) = _logs(root).glob("crash-wm-*.log")
        body = report.read_text()
        assert "test logging panic" in body and "diagnostics.rs:" in body
        assert "version=" in body and "commit=" in body
        assert "Recent log records:" in body and "msg=starting" in body
        assert str(report).encode() in result.stderr


def rotation():
    with scratch() as root:
        result = sp.run(
            [BIN / "wm", "--backend", "headless"],
            env={
                "XDG_STATE_HOME": str(root / "state"),
                "STILRA_LOG": "test=debug",
                "WM_TEST_LOG": "rotate",
            },
            stdout=sp.DEVNULL,
            stderr=sp.DEVNULL,
            timeout=2,
        )
        # No runtime directory. The startup error flushes the producer before exit.
        assert result.returncode != 0
        active, first, second = sorted(_logs(root).glob("wm.log*"))
        limit = 2 * 1024 * 1024
        assert all(0 < path.stat().st_size <= limit for path in (active, first, second))
        assert all(path.stat().st_size > limit - 8193 for path in (first, second))
        records = active.read_text()
        assert "sequence=899 " in records and "sequence=0 " not in second.read_text()


def filtering():
    for level, input_debug, output_debug in (
        ("info", False, False),
        ("input=debug", True, False),
        ("debug", True, True),
    ):
        with session(env={"STILRA_LOG": level}) as current:
            current.finish()
            body = (_logs(current.path) / "wm.log").read_text()
            assert ("msg=input diagnostics enabled" in body) == input_debug
            assert ("msg=output diagnostics enabled" in body) == output_debug
            assert "level=Info component=wm category=startup" in body


def app_exit():
    with scratch() as root:
        app = root / "fake-app"
        app.write_text("#!/bin/sh\nprintf stdout-marker\nprintf stderr-marker >&2\nexit 3\n")
        app.chmod(0o700)

        with session(config=f'terminal = "{app}"\n') as current:
            current.send("Super+Return")
            pattern = rb"category=launch .*child_pid=[0-9]+ msg=exit status: 3$"
            exit_line = line(current.wm.stderr, pattern)
            assert b"command=" in exit_line and str(app).encode() in exit_line
            current.finish()
            logs = _logs(current.path)
            assert (logs / "apps/fake-app.log").read_bytes() == b"stdout-markerstderr-marker"
            assert exit_line.strip() in (logs / "wm.log").read_bytes()


def protocol():
    # A synthetic client intentionally violates the surface role rules.
    with session() as current:
        client = current.process([HELPER, "proto-lock-role"])
        assert client.wait(timeout=2) == 0
        current.wm.send_signal(signal.SIGUSR2)
        assert current.wm.wait(timeout=2) == 0
        lines = (_logs(current.path) / "wm.log").read_text().splitlines()
        assert any(
            "category=protocol client=" in line and "msg=surface already has a role" in line
            for line in lines
        )


def bad_dmabuf():
    with session() as current:
        # A normal client does not pass a shared-memory fd as a dma-buf.
        bad = current.process([HELPER, "95", "dma-bad-descriptor"])
        assert bad.wait(timeout=2) == 0
        current.finish()
        records = (_logs(current.path) / "wm.log").read_text()
        assert "msg=dma-buf import failed: descriptor is not an importable dma-buf" in records


def unmapped_toplevel():
    env = {"WM_TEST_TIME_SCALE": "100", "WM_TEST_WITHHOLD_CONFIGURE": "1"}

    with files_session(wm_env=env) as (current, _, _, _):
        # Withhold the first configure so Files stays unmapped during startup.
        line(current.wm.stderr, rb"msg=toplevel still unmapped after first commit")
        current.finish()
        records = (_logs(current.path) / "wm.log").read_text()
        assert any(
            'app_id=Some("files")' in record
            and "msg=toplevel still unmapped after first commit" in record
            for record in records.splitlines()
        )
        assert "msg=first commit" in records
