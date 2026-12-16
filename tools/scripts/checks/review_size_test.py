"""Check the read-only review preview against an isolated Git history."""

import subprocess
import tempfile
import unittest
from contextlib import chdir
from pathlib import Path

from review_size import measure, preview


class ReviewTests(unittest.TestCase):
    def test_refuse_binary_counts(self):
        with self.assertRaisesRegex(ValueError, "binary Rust input.*demo.rs"):
            measure(b"-\t-\tdemo.rs\0")

    def test_path_bytes(self):
        data = measure(
            b"3\t2\tpackages/a/src/\n\xff.rs\x001\t0\tpackages/a/tests/a.rs\0"
        )
        self.assertEqual(data["component_count"], 1)
        self.assertEqual(data["rust"]["production"]["added"], 3)
        self.assertEqual(data["rust"]["tests"]["paths"], 1)

    def test_trailers_and_staged_scope(self):
        def git(*args):
            return subprocess.check_output(
                [
                    "git",
                    "-c",
                    "user.name=Review",
                    "-c",
                    "user.email=test@example.invalid",
                    *args,
                ]
            )

        with tempfile.TemporaryDirectory() as folder, chdir(folder):
            git("init", "--quiet")
            git("commit", "--allow-empty", "-m", "baseline")
            Path("code.rs").write_text("one\ntwo\n")
            git("add", "code.rs")
            git("commit", "-m", "change", "-m", "Development-Log: First")
            Path("code.rs").write_text("staged\n")
            Path("tests.rs").write_text("test\n")
            git("add", "code.rs", "tests.rs")
            Path("code.rs").write_text("extra\nline\n")
            before = git("diff", "--cached")
            report = preview(
                "HEAD^", b"subject\n\nDevelopment-Log: Second\nOther: ignore\n"
            )
            self.assertEqual(report["log_preview"], ["First", "Second"])
            self.assertEqual(
                report["rust"]["all"], {"paths": 2, "added": 2, "deleted": 0}
            )
            self.assertEqual(preview("HEAD")["rust"]["production"]["deleted"], 2)
            self.assertEqual(git("diff", "--cached"), before)


if __name__ == "__main__":
    unittest.main()
