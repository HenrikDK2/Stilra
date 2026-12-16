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
    "echo hi; cargo check",
]
JOBS = [
    "CARGO_BUILD_JOBS=2 tools/scripts/dev/dev cargo nextest run",
    "cd x && CARGO_BUILD_JOBS=1 cargo check",
    "export CARGO_BUILD_JOBS=4",
    "cargo build -j 2",
    "cargo build -j2",
    "cargo test --jobs 2 -p stilra-config",
    "cargo test --jobs=2 -p stilra-config",
    "just -j 2 check",
    "tools/scripts/dev/dev cargo build -j 2",
    "NEXTEST_TEST_THREADS=2 cargo nextest run",
    "RUST_TEST_THREADS=1 tools/scripts/dev/dev just test",
    "CARGO_BUILD_JOBS=$(nproc) cargo check -p stilra-config",
]
JOBS_ALLOWED = [
    "make -j",
    "make -j 8",
    "nix build -j 4 .#x",
    "journalctl -j",
    "tools/scripts/dev/dev nix build -j 4",
    "cargo build -j $(nproc)",
    "NEXTEST_TEST_THREADS=$(nproc) cargo nextest run",
    "RUST_TEST_THREADS=abc cargo test -p stilra-config",
    "cargo nextest run -p stilra-config",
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

    def test_jobs_limit_blocked_in_any_mode(self):
        for cmd in JOBS:
            self.assertEqual(guard.verdict(cmd, False), guard.JOBS_MSG, cmd)
            self.assertEqual(guard.verdict(cmd, True), guard.JOBS_MSG, cmd)

    def test_jobs_limit_allows_unrelated(self):
        for cmd in JOBS_ALLOWED:
            self.assertIsNone(guard.verdict(cmd, True), cmd)

    def test_sleep_polling(self):
        for cmd in SLEEPS:
            self.assertEqual(guard.verdict(cmd, False), guard.SLEEP_MSG, cmd)
        self.assertEqual(guard.verdict("sleep 30", True), guard.SLEEP_MSG)
        self.assertIsNone(guard.verdict("while true; do sleep 2; done", True))


if __name__ == "__main__":
    unittest.main()
