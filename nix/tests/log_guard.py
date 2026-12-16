"""Interrupt a blocked interaction when a private desktop log reports a problem."""

import os
import re
import select
import signal
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import ExitStack
from pathlib import Path

from directory_events import CREATE, MODIFY, MOVED_TO, DirectoryEvents

DAEMON_PROBLEM = re.compile(r"^\[[WE]\]\[|^[WE] \d\d:|-(?:WARNING|CRITICAL|ERROR) \*\*:")


def assert_sandbox_log_isolation():
    # A writable mount of the target would expose this pretend host log directory.
    target = Path(__file__).resolve().parents[2] / ".target"
    target.mkdir(exist_ok=True)

    with tempfile.TemporaryDirectory(dir=target) as host_logs:
        marker = Path(host_logs) / "wm.log"
        sandbox_marker = Path("/workspace/.target") / marker.relative_to(target)
        result = subprocess.run(
            ["tools/scripts/dev/sandbox", "/bin/sh", "-ec", 'touch "$1"', "sh", sandbox_marker],
            env=dict(os.environ, STILRA_LOG_DIR=host_logs),
            capture_output=True,
        )
        assert result.returncode == 1, result
        assert b"sandbox build output overlaps host state:" in result.stderr, result.stderr
        assert not marker.exists(), marker


def inspect_diagnostics(root, env):
    problems_cli = Path(__file__).resolve().parent / "problems.py"
    home = root / "report-home"
    home.mkdir(exist_ok=True)
    crash_env = dict(env, HOME=str(home), STILRA_CRASH_SETTLE="0")
    subprocess.run(["stilra", "report", "--crash"], check=True, env=crash_env)
    assert any(path.stat().st_size > 0 for path in home.glob("stilra-report-*.zip"))
    problems = subprocess.check_output(
        ["python3", "-I", problems_cli, "--level", "error"], env=env, text=True
    )
    assert "level=Error" not in problems, problems


class LogGuard:
    def __init__(self, *directories, daemon_warnings=None):
        self.directories = directories
        self.daemon_warnings = daemon_warnings or {}
        self.step = "start greeter"
        self.started = time.monotonic()
        self.rules = ()
        self.failure = None
        self.positions = {}
        self.lock = threading.Lock()

    def __enter__(self):
        self.stack = ExitStack()
        paths = [path for root in self.directories for path in (root, root / "apps")]

        for path in paths:
            path.mkdir(parents=True, exist_ok=True)

        self.watches = [
            self.stack.enter_context(DirectoryEvents(path, CREATE | MODIFY | MOVED_TO))
            for path in paths
        ]
        self.stop, self.writer = os.pipe()

        for fd in (self.stop, self.writer):
            self.stack.callback(os.close, fd)

        previous = signal.signal(signal.SIGUSR1, self.interrupt)
        self.stack.callback(signal.signal, signal.SIGUSR1, previous)
        self.worker = threading.Thread(target=self.watch)
        self.worker.start()

        return self

    def interrupt(self, *_):
        raise RuntimeError(self.failure)

    def begin(self, name, rules=()):
        """Rules are (category, full message regex, reason or bug reference[, "Error"]).

        Rules excuse warnings; an error is excused only when its rule names "Error".
        """
        with self.lock:
            self.scan()
            self.record_time()
            self.step = name
            self.rules = tuple(rules)

            if any(not all(rule) for rule in self.rules):
                raise ValueError("each expected warning needs a category, pattern and reason")

    def record_time(self):
        # The suite prints these lines with JOURNEY_TIMING=1 to locate slow steps.
        now = time.monotonic()
        print(f"journey-step {now - self.started:.3f} {self.step}", file=sys.stderr, flush=True)
        self.started = now

    def scan(self):
        for root in self.directories:
            self.scan_directory(root)

    def scan_directory(self, root):
        for path in (*root.glob("*.log"), *root.glob("apps/*.log")):
            daemon_warning = self.daemon_warnings.get(path.name) if path.parent == root else None

            with path.open("rb") as stream:
                stat = os.fstat(stream.fileno())
                inode, offset = self.positions.get(path, (None, 0))

                if inode == stat.st_ino and offset <= stat.st_size:
                    stream.seek(offset)

                while raw := stream.readline():
                    if not raw.endswith(b"\n"):
                        break

                    self.positions[path] = stat.st_ino, stream.tell()
                    line = raw.decode(errors="replace").rstrip()
                    record = re.search(
                        r"\blevel=(Warn|Error) component=\S+ category=(\S+).*? msg=(.*)", line
                    )

                    if record:
                        if any(
                            level == record[1]
                            and category == record[2]
                            and re.fullmatch(pattern, record[3])
                            for category, pattern, _, *level_given in self.rules
                            for level in [level_given[0] if level_given else "Warn"]
                        ):
                            continue
                    elif daemon_warning and DAEMON_PROBLEM.search(line):
                        if daemon_warning.fullmatch(line):
                            continue
                    elif path.parent.name != "apps" or not re.search(
                        r"panicked at|segmentation fault|fatal signal|core dumped"
                        r"|assertion .* failed",
                        line,
                        re.I,
                    ):
                        continue

                    raise RuntimeError(f"{self.step} [{path.name}] {line}")

    def watch(self):
        try:
            descriptors = [watch.fd for watch in self.watches]

            while True:
                ready, _, _ = select.select([self.stop, *descriptors], [], [])

                if self.stop in ready:
                    return

                for fd in ready:
                    os.read(fd, 65536)

                with self.lock:
                    self.scan()
        except Exception as error:
            self.failure = str(error)
            os.kill(os.getpid(), signal.SIGUSR1)

    def __exit__(self, *exc):
        try:
            os.write(self.writer, b"x")
            self.worker.join()

            if exc[0] is None:
                self.scan()
                self.record_time()
        finally:
            self.stack.close()
