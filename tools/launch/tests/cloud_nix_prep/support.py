"""Per-test worktrees and bounded child processes for cloud Nix preparation."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

from fake_nix import PATH_A, PATH_B, state

HERE = Path(__file__).resolve().parent


class PreparationCase(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="stilra-nix-prep-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.write("flake.nix", "fixture flake\n")
        self.write(
            "flake.lock",
            json.dumps(
                {
                    "nodes": {
                        rev: {
                            "locked": {
                                "type": "github",
                                "owner": "fixture",
                                "repo": rev,
                                "rev": rev,
                                "narHash": "hash-" + rev,
                            }
                        }
                        for rev in ("a", "b")
                    }
                }
            ),
        )
        self.write("nix/a.nix", "1")
        self.write("nix/b.nix", "23")
        self.write("proxy-ca", "fixture CA\n")
        self.write("state.json", json.dumps({"valid": [PATH_A, PATH_B]}))
        self.stamp = self.root / ".target/dev-env/cloud-nix-prep.stamp"

    def write(self, name, contents):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)
        return path

    def start(self, mode="normal", action="main"):
        child = subprocess.Popen(
            [sys.executable, str(HERE / "runner.py"), str(self.root), mode, action],
            env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"},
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

    def finish(self, child):
        try:
            output, error = child.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            self.stop(child)
            self.fail("preparation fixture retained a lock")
        return subprocess.CompletedProcess(child.args, child.returncode, output, error)

    def invoke(self, mode="normal", action="main"):
        return self.finish(self.start(mode, action))

    def success(self, mode="normal", action="main"):
        result = self.invoke(mode, action)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def events(self):
        log = self.root / "calls.jsonl"
        return (
            [json.loads(line) for line in log.read_text().splitlines()]
            if log.exists()
            else []
        )

    def count(self, *prefix):
        return sum(event[: len(prefix)] == list(prefix) for event in self.events())

    def await_build(self):
        deadline = time.monotonic() + 2
        while time.monotonic() < deadline:
            if self.count("nix", "build"):
                return
            time.sleep(0.005)
        self.fail("fixture did not reach dry-run")

    def remove_store_path(self, path):
        with state(self.root) as current:
            current["valid"].remove(path)

    def add_store_path(self, path):
        with state(self.root) as current:
            current["valid"] = sorted(set(current["valid"]) | {path})

    def assert_store_path(self, path):
        with state(self.root) as current:
            self.assertIn(path, current["valid"])

    def manifest(self):
        try:
            return json.loads(self.stamp.read_text())
        except (json.JSONDecodeError, FileNotFoundError) as error:
            self.fail(f"missing versioned completion manifest: {error}")
