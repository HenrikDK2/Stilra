"""Cases for the Bash PreToolUse guard."""

import importlib.util
import io
import json
import os
import tempfile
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
RAW_BLOCKED = [
    'grep -n "x" -r dir | head -3; sed -n 80,140p file.rs',
    "grep -rn foo src | head",
    "rg foo src",
    "find . -name '*.rs'",
    "cat a.rs",
    "cat a.rs b.rs | head -20",
    "head -20 a.rs",
    "tail -n 30 a.rs",
    "sed -n 80,140p file.rs",
    "sed -n '5p' file.rs",
    "sed -n '10,$p' file.rs",
    "awk '/x/ {print $1}' a.rs",
    "ls -R src",
    "ls -laR src",
    "cd x && grep foo a.rs",
    "echo hi || cat a.rs",
    "echo hi\ncat a.rs",
    "FOO=1 grep foo a.rs",
    "for f in a b; do grep foo $f; done",
    "(cat a.rs)",
    "tools/scripts/dev/dev grep foo a.rs",
]
RAW_ALLOWED = [
    "git log --oneline | head -5",
    "git diff | grep foo",
    "tools/scripts/dev/dev cargo check -p x 2>&1 | grep error",
    "cargo fmt 2>&1 | tail -5",
    "ls | head",
    "ls src",
    "sed -i 's/a/b/' file.rs",
    "sed -i -n 's/a/b/p' file.rs",
    "sed -n 's/a/b/p'",
    "cat > f.txt <<'EOF'\ngrep foo\ncat x\nEOF",
    "cat <<EOF > f.txt\nhead x\nEOF",
    "python3 -c \"print(1)\ncat\"",
    "python3 edit.py",
    "tools/scripts/dev/q grep -rn foo src",
    "tools/scripts/dev/q bash -c 'grep foo a.rs; cat b.rs | head'",
    "tools/scripts/dev/q -s find . -name x",
    "echo 'a; grep b'",
]


class GuardTests(unittest.TestCase):
    def setUp(self):
        # The bare-cargo rule only applies outside the dev shell; these cases assume inside.
        patch = mock.patch.dict(os.environ, {"STILRA_DEV_ENV": "1"})
        patch.start()
        self.addCleanup(patch.stop)

    def test_blocked_foreground(self):
        for cmd in BLOCKED:
            self.assertTrue(guard.verdict(cmd, False).endswith(guard.HEAVY_MSG), cmd)

    def test_compound_names_segment(self):
        msg = guard.verdict("echo hi; cargo check", False)
        self.assertIn("`cargo check`", msg)
        self.assertIn("nothing in this command ran", msg)
        self.assertEqual(guard.verdict("cargo build", False), guard.HEAVY_MSG)

    def test_q_log_head_tail(self):
        for cmd in ("head -n 20 /tmp/q-abc123.log", "tail -n 5 /tmp/q-abc123.log", "tail -20 /tmp/q-x1.log"):
            self.assertIsNone(guard.verdict(cmd, False), cmd)
        for cmd in ("head -n 20 /tmp/other.log", "tail -n 5 a.rs /tmp/q-x1.log", "tail -f /tmp/q-x1.log"):
            self.assertEqual(guard.verdict(cmd, False), guard.RAW_MSG, cmd)

    def test_rewrite_has_no_decision(self):
        payload = {"tool_name": "Bash", "tool_input": {"command": "git fetch origin"}}
        out = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO(json.dumps(payload))), mock.patch("sys.stdout", out):
            self.assertEqual(guard.main(), 0)
        hso = json.loads(out.getvalue())["hookSpecificOutput"]
        self.assertNotIn("permissionDecision", hso)
        self.assertEqual(hso["updatedInput"]["command"], "git fetch -q origin")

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
        self.assertIsNone(guard.verdict("sleep 30", True))
        self.assertIsNone(guard.verdict("while true; do sleep 2; done", True))
        until = "until test -f /tmp/done; do sleep 120; done; echo finished"
        self.assertEqual(guard.verdict(until, False), guard.SLEEP_MSG)
        self.assertIsNone(guard.verdict(until, True))

    def run_main(self, payload):
        err = io.StringIO()
        with mock.patch("sys.stdin", io.StringIO(json.dumps(payload))), \
                mock.patch("sys.stderr", err):
            return guard.main(), err.getvalue()

    def test_main_sleep_forms(self):
        loop = "until test -f /tmp/done; do sleep 120; done; echo finished"
        fg = {"tool_name": "Bash", "tool_input": {"command": loop}}
        bg = {"tool_name": "Bash", "tool_input": {"command": loop, "run_in_background": True}}
        mon = {"tool_name": "Monitor", "tool_input": {"command": "while true; do sleep 60; done"}}
        self.assertEqual(self.run_main(fg), (2, guard.SLEEP_MSG + "\n"))
        self.assertEqual(self.run_main(bg), (0, ""))
        self.assertEqual(self.run_main(mon), (0, ""))

    def test_whole_file_reads(self):
        with tempfile.TemporaryDirectory() as d:
            for name, n in (("big.txt", 450), ("small.txt", 20)):
                with open(os.path.join(d, name), "w") as f:
                    f.write("x\n" * n)
            for cmd in ("cat big.txt", "sed -n p big.txt", "sed -n '1,$p' big.txt",
                        "cat small.txt", "sed -n '5,20p' big.txt", "cat big.txt | head -5"):
                self.assertEqual(guard.verdict(cmd, False, d), guard.RAW_MSG, cmd)
            self.assertTrue(guard.whole_read("cat big.txt", d))
            self.assertFalse(guard.whole_read("cat small.txt", d))

    def test_raw_reads_blocked(self):
        for cmd in RAW_BLOCKED:
            self.assertEqual(guard.verdict(cmd, False), guard.RAW_MSG, cmd)
            self.assertEqual(guard.verdict(cmd, True), guard.RAW_MSG, cmd)

    def test_raw_reads_allowed(self):
        for cmd in RAW_ALLOWED:
            self.assertIsNone(guard.verdict(cmd, False), cmd)

    def test_git_rewrites(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(guard.rewrite("git fetch origin dev", d), "git fetch -q origin dev")
            self.assertIsNone(guard.rewrite("git fetch -q origin", d))
            out = guard.rewrite("git show HEAD", d)
            self.assertIn("git show --stat HEAD; git show HEAD | head -200", out)
            self.assertIn("git diff --stat", guard.rewrite("git diff origin/dev", d))
            self.assertIsNone(guard.rewrite("git diff --full HEAD", d))
            self.assertIsNone(guard.rewrite("git show HEAD:a.txt", d))
            self.assertIsNone(guard.rewrite("git diff HEAD -- a", d))
            open(os.path.join(d, "a.txt"), "w").close()
            self.assertIsNone(guard.rewrite("git diff a.txt", d))
            self.assertIsNone(guard.rewrite("git diff HEAD | wc -l", d))

    def test_q_wrap(self):
        out = guard.rewrite("grep -rn foo src", "/")
        self.assertIn("/tools/scripts/dev/q bash -c ", out)
        self.assertIsNone(guard.rewrite("grep foo | head", "/"))
        self.assertIsNone(guard.rewrite("grep -rn foo src", "/", True))
        self.assertIsNone(guard.rewrite("ls", "/"))


if __name__ == "__main__":
    unittest.main()
