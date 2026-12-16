"""Per-test worktrees and bounded child processes for cloud Nix preparation."""

import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from fake_nix import PATH_A, PATH_B, state
from launch_case import LaunchCase


class PreparationCase(LaunchCase):
    root_prefix = "stilra-nix-prep-"

    def setUp(self):
        super().setUp()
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

    def start(self, mode="normal", action="main"):
        return self.spawn(
            [sys.executable, str(HERE / "runner.py"), str(self.root), mode, action],
            env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1"},
        )

    def finish(self, child):
        return super().finish(child, reason="preparation fixture retained a lock")

    def invoke(self, mode="normal", action="main"):
        return self.finish(self.start(mode, action))

    def success(self, mode="normal", action="main"):
        result = self.invoke(mode, action)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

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
