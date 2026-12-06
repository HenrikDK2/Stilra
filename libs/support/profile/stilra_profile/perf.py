"""Optional perf call graphs and flat hot-function summary."""

import os
import shutil
import signal
import subprocess


class Perf:
    def __init__(self, directory, pid, enabled):
        self.path = directory / "perf.data"
        self.executable = shutil.which("perf") if enabled else None
        self.child = None
        self.interrupted = False

        if self.executable:
            try:
                self.child = subprocess.Popen(
                    [
                        self.executable,
                        "record",
                        "-e",
                        "cpu-clock",
                        "-F",
                        "49",
                        "-g",
                        "-p",
                        str(pid),
                        "-o",
                        self.path,
                    ],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    start_new_session=True,
                )
            except OSError:
                pass

    def interrupt(self):
        if self.child is not None and not self.interrupted:
            self.child.send_signal(signal.SIGINT)
            self.interrupted = True

    def close(self):
        if self.child is None:
            return

        self.interrupt()
        child, self.child = self.child, None

        try:
            status = child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            status = child.wait()

        if status not in (0, -signal.SIGINT, 128 + signal.SIGINT):
            self.path.unlink(missing_ok=True)


def hot_functions(directory):
    executable = shutil.which("perf")
    data = directory / "perf.data"
    cached = directory / "perf-hot.txt"

    if not cached.exists() and executable and data.exists():
        try:
            result = subprocess.run(
                [
                    executable,
                    "report",
                    "--stdio",
                    "--no-children",
                    "-g",
                    "none",
                    "--percent-limit",
                    "1",
                    "--sort",
                    "dso,symbol",
                    "-i",
                    data,
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                env={**os.environ, "LC_ALL": "C"},
                text=True,
                timeout=30,
            )
        except (OSError, subprocess.TimeoutExpired):
            return []

        rows = [
            line.strip()
            for line in result.stdout.splitlines()
            if "%" in line and not line.startswith("#")
        ]

        if result.returncode == 0 and rows:
            cached.write_text("\n".join(rows[:15]) + "\n")

    return cached.read_text().splitlines() if cached.exists() else []
