"""Isolated file trees and subprocesses for the checked-in developer wrapper."""

import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[3]
sys.path.insert(0, str(HERE.parent))

from launch_case import LaunchCase

CWD_COMMAND = [sys.executable, "-c", "import os; print(os.getcwd())"]


class EnvironmentCase(LaunchCase):
    root_prefix = "stilra-dev-env-"

    def setUp(self):
        super().setUp()
        self.write("flake.nix", "fixture flake\n")
        self.write("flake.lock", "fixture lock\n")
        self.write("tools/scripts/dev/mold-linker", "fixture linker\n")
        self.write("nix/a.nix", "1")
        self.write("nix/b.nix", "23")
        shutil.copy2(
            REPO / "tools/scripts/dev/dev", self.root / "tools/scripts/dev/dev"
        )
        shutil.copy2(
            REPO / "tools/scripts/dev/shared-cache",
            self.root / "tools/scripts/dev/shared-cache",
        )
        (self.root / "bin").mkdir()
        for name in ("nix", "prep"):
            (self.root / "bin" / name).symlink_to(HERE / "fake_nix.py")
        self.origin = self.root / "caller-directory"
        self.origin.mkdir()
        self.directory = self.root / ".target/dev-env"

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
        return self.spawn(
            [str(script or self.root / "tools/scripts/dev/dev"), *args],
            cwd=self.origin,
            env=self.environment(mode, **extra),
        )

    def finish(self, child, timeout=5):
        return super().finish(
            child,
            timeout=timeout,
            reason="developer wrapper retained a lock or failed to stop its child",
        )

    def invoke(self, args=(), mode="normal", **extra):
        return self.finish(self.start(args, mode, **extra))

    def success(self, args=(), mode="normal", **extra):
        result = self.invoke(args, mode, **extra)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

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
