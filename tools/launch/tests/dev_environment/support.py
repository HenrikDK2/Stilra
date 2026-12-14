"""Isolated file trees and subprocesses for the checked-in developer wrapper."""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
CWD_COMMAND = [sys.executable, "-c", "import os; print(os.getcwd())"]


class EnvironmentCase(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="stilra-dev-env-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.write("flake.nix", "fixture flake\n")
        self.write("flake.lock", "fixture lock\n")
        self.write("scripts/dev/mold-linker", "fixture linker\n")
        self.write("nix/a.nix", "1")
        self.write("nix/b.nix", "23")
        shutil.copy2(REPO / "scripts/dev/dev", self.root / "scripts/dev/dev")
        (self.root / "bin").mkdir()
        for name in ("nix", "prep"):
            (self.root / "bin" / name).symlink_to(HERE / "fake_nix.py")
        self.origin = self.root / "caller-directory"
        self.origin.mkdir()
        self.directory = self.root / ".target/dev-env"

    def write(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)
        return path

    def environment(self, mode="normal", **extra):
        env = os.environ.copy()
        for name in ("STILRA_DEV_ENV", "STILRA_DEV_REFRESH", "STILRA_DEV_PREPPED"):
            env.pop(name, None)
        env.update(
            {
                "PATH": str(self.root / "bin") + os.pathsep + env["PATH"],
                "DEV_TEST_ROOT": str(self.root),
                "DEV_TEST_MODE": mode,
                "STILRA_NIX_PREP": str(self.root / "bin/prep"),
            }
        )
        env.update(extra)
        return env

    def start(self, args=(), mode="normal", script=None, **extra):
        child = subprocess.Popen(
            [str(script or self.root / "scripts/dev/dev"), *args],
            cwd=self.origin,
            env=self.environment(mode, **extra),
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

    def finish(self, child, timeout=5):
        try:
            output, error = child.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.communicate()
            self.fail("developer wrapper retained a lock or failed to stop its child")
        return subprocess.CompletedProcess(child.args, child.returncode, output, error)

    def invoke(self, args=(), mode="normal", **extra):
        return self.finish(self.start(args, mode, **extra))

    def success(self, args=(), mode="normal", **extra):
        result = self.invoke(args, mode, **extra)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def events(self):
        log = self.root / "calls.jsonl"
        return (
            [json.loads(line) for line in log.read_text().splitlines()]
            if log.exists()
            else []
        )

    def count(self, action):
        return sum(item["action"] == action for item in self.events())

    def await_event(self, action):
        deadline = time.monotonic() + 2
        while time.monotonic() < deadline:
            if self.count(action):
                return
            time.sleep(0.005)
        self.fail(f"fixture did not reach {action}")

    def assert_no_attempt_files(self):
        self.assertEqual(list(self.directory.glob(".new.*")), [])
        self.assertEqual(list(self.directory.glob(".log.*")), [])
