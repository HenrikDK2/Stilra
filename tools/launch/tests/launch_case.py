"""Shared disposable root, file helpers and subprocess cleanup for launch fixture cases."""

import json
import os
import signal
import subprocess
import tempfile
import unittest
from pathlib import Path


class LaunchCase(unittest.TestCase):
    root_prefix = "stilra-launch-"

    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix=self.root_prefix)
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def write(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)
        return path

    def spawn(self, args, *, env=None, cwd=None):
        child = subprocess.Popen(
            args,
            cwd=cwd,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        self.addCleanup(self.stop, child)
        return child

    def stop(self, child):
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGKILL)
        child.communicate()

    def finish(self, child, *, timeout=5, reason="fixture did not finish"):
        try:
            output, error = child.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.stop(child)
            self.fail(reason)
        return subprocess.CompletedProcess(child.args, child.returncode, output, error)

    def events(self):
        log = self.root / "calls.jsonl"
        return (
            [json.loads(line) for line in log.read_text().splitlines()]
            if log.exists()
            else []
        )
