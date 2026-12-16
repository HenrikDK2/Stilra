"""Cases for the Bash PreToolUse guard."""

import importlib.util
import os
import unittest
from unittest import mock
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "bash_guard", Path(__file__).with_name("bash-guard.py")
)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)

BLOCKED = [
    "cargo build",
    "cargo test --workspace",
    "cargo clippy --all-targets",
    "cargo test -p stilra-wm",
    "cargo check -p stilra-bench",
    "cargo build -p stilra-config --release",
    "cargo build --timings -p stilra-config",
    "cargo build --profile fast",
    "just stress",
    "just bench-wm",
    "just session",
    "nix build .#x",
    "nix flake check",
    "tools/scripts/dev/dev cargo build",
    "tools/scripts/dev/dev just stress",
    "cd x && cargo test",
    "cd x && CARGO_BUILD_JOBS=2 tools/scripts/dev/dev cargo nextest run",
    "echo hi; cargo check",
]
ALLOWED = [
    "cargo test -p stilra-config foo",
    "cargo check -p stilra-config",
    "tools/scripts/dev/dev cargo check -p stilra-config",
    "cd x && cargo test -p stilra-config",
    "just check-docs",
    "cargo fmt",
    "sleep 5",
    "ls && sleep 10",
]
SLEEPS = [
    "sleep 30",
    "sleep 1m",
    "cd x && sleep 11",
    "while true; do ls; sleep 2; done",
]


class GuardTests(unittest.TestCase):
    def setUp(self):
        # The bare-cargo rule only applies outside the dev shell; these cases assume inside.
        patch = mock.patch.dict(os.environ, {"STILRA_DEV_ENV": "1"})
        patch.start()
        self.addCleanup(patch.stop)

    def test_blocked_foreground(self):
        for cmd in BLOCKED:
            self.assertEqual(guard.verdict(cmd, False), guard.HEAVY_MSG, cmd)

    def test_background_allows_heavy(self):
        for cmd in BLOCKED:
            self.assertIsNone(guard.verdict(cmd, True), cmd)

    def test_allowed(self):
        for cmd in ALLOWED:
            self.assertIsNone(guard.verdict(cmd, False), cmd)

    def test_sleep_polling(self):
        for cmd in SLEEPS:
            self.assertEqual(guard.verdict(cmd, False), guard.SLEEP_MSG, cmd)
        self.assertEqual(guard.verdict("sleep 30", True), guard.SLEEP_MSG)
        self.assertIsNone(guard.verdict("while true; do sleep 2; done", True))


if __name__ == "__main__":
    unittest.main()
