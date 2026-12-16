"""Exercise actual session CLI publication under a bounded fixture supervisor."""

import ctypes
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def adopt_detached_fixture():
    libc = ctypes.CDLL(None, use_errno=True)
    # PR_SET_CHILD_SUBREAPER: detached fixture children stay owned by this test.
    if libc.prctl(36, 1, 0, 0, 0) != 0:
        raise OSError(ctypes.get_errno(), "could not supervise detached fixture")


def reap_fixture(pid):
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline:
        if os.waitpid(pid, os.WNOHANG)[0] == pid:
            return
        time.sleep(0.005)
    raise AssertionError(f"fixture process {pid} did not exit")


def cleanup_fixture_children(pid_file):
    deadline = time.monotonic() + 2
    while True:
        recorded = pid_file.read_text().strip() if pid_file.exists() else ""
        if recorded:
            pid = int(recorded)
            try:
                # Only signal a child still owned by this fixture supervisor.
                if os.waitpid(pid, os.WNOHANG)[0] == 0:
                    os.kill(pid, signal.SIGKILL)
            except (ChildProcessError, ProcessLookupError):
                pass
        try:
            os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return
        if time.monotonic() >= deadline:
            raise AssertionError("fixture children did not exit")
        time.sleep(0.005)


class SessionFixture:
    def __init__(self, root, launcher, case):
        self.root = root
        self.launcher = launcher
        self.runtime = root / "runtime"
        self.state = self.runtime / "process.json"
        fixtures = root / "tools/fixtures"
        fixtures.mkdir(parents=True)
        (fixtures / "standard-config").write_text('wallpaper = "{wallpaper}"\n')
        (fixtures / "wallpaper.png").write_bytes(b"")
        profile = root / "target/bench-fast"
        profile.mkdir(parents=True)
        (profile / "stilra-wm").symlink_to(Path(__file__).with_name("wm.sh"))
        self.env = {
            "PATH": os.environ["PATH"],
            "CARGO_TARGET_DIR": str(root / "target"),
            "WM_SESSION_DIR": str(self.runtime),
            "SESSION_PUBLICATION_PID_FILE": str(root / "wm.pid"),
            "SESSION_PUBLICATION_FAIL_STATE": str(int(case == "publication-failure")),
        }

    def invoke(self, command):
        child = subprocess.Popen(
            [self.launcher, "session", command],
            cwd=self.root,
            env=self.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            stdout, stderr = child.communicate(timeout=2)
        except subprocess.TimeoutExpired as error:
            child.kill()
            stdout, stderr = child.communicate(timeout=2)
            raise AssertionError(f"session {command} timed out: {stderr!r}") from error
        return child.returncode, stdout.decode(), stderr.decode()

    def publication_failure(self):
        assert not self.state.exists()
        status, _, error = self.invoke("start")
        pid = int((self.root / "wm.pid").read_text())
        assert status != 0
        assert f"session state {self.state}:" in error, error
        assert "remove stale session state" not in error, error
        assert self.state.is_dir()
        # Check before supervisor cleanup: startup itself must kill and reap it.
        assert not Path(f"/proc/{pid}").exists(), (
            f"publication left process {pid} behind"
        )

    def start_stop(self):
        status, stdout, error = self.invoke("start")
        assert status == 0, error
        assert "WAYLAND_DISPLAY=wm-session" in stdout, stdout
        pid = int((self.root / "wm.pid").read_text())
        token = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[19]
        assert json.loads(self.state.read_text()) == [pid, token]
        assert os.waitpid(pid, os.WNOHANG) == (0, 0), (
            "start did not detach a live child"
        )
        status, _, error = self.invoke("stop")
        assert status == 0, error
        assert not self.state.exists()
        reap_fixture(pid)
        assert not Path(f"/proc/{pid}").exists()


def main():
    launcher, case = sys.argv[1:]
    adopt_detached_fixture()
    with tempfile.TemporaryDirectory(prefix="stilra-publication-cli-") as directory:
        fixture = SessionFixture(Path(directory), launcher, case)
        try:
            if case == "publication-failure":
                fixture.publication_failure()
            elif case == "start-stop":
                fixture.start_stop()
            else:
                raise AssertionError(f"unknown fixture case: {case}")
        finally:
            cleanup_fixture_children(fixture.root / "wm.pid")


if __name__ == "__main__":
    main()
