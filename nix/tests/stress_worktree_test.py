import subprocess
import tempfile
import unittest
from pathlib import Path

from stress_worktree import verify_worktree

ENTRY = "ab12" * 8


def git(tree, *args):
    return subprocess.run(
        ["git", "-C", str(tree), "-c", "user.name=t", "-c", "user.email=t@t", *args],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


class VerifyWorktree(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.base = Path(temporary.name) / "cache"
        self.tree = self.base / ENTRY / "tree"
        self.tree.mkdir(parents=True)
        git(self.tree, "init", "-q")
        (self.tree / ".gitignore").write_text(".target\n")
        git(self.tree, "add", ".gitignore")
        git(self.tree, "commit", "-qm", "x")
        self.revision = git(self.tree, "rev-parse", "HEAD")

    def check(self, worktree=None, cached=True, revision=None):
        manifest = {"worktree": str(worktree or self.tree), "worktree_cached": cached}
        verify_worktree(manifest, revision or self.revision, self.base)

    def test_clean_cached_checkout(self):
        (self.tree / ".target").mkdir()
        self.check()

    def test_cached_rejections(self):
        with self.assertRaises(AssertionError):
            self.check(revision="0" * 40)
        with self.assertRaises(AssertionError):
            self.check(cached=False)
        outside = self.base.parent / "other" / "tree"
        with self.assertRaises(AssertionError):
            self.check(worktree=outside)
        (self.tree / "stray").write_text("x")
        with self.assertRaises(AssertionError):
            self.check()

    def test_cached_checkout_must_exist(self):
        gone = self.base / ("cd34" * 8) / "tree"
        with self.assertRaises(AssertionError):
            self.check(worktree=gone)

    def test_uncached_worktree_must_be_removed(self):
        outside = self.base.parent / "stress-worktrees" / "label"
        self.check(worktree=outside, cached=False)
        outside.mkdir(parents=True)
        with self.assertRaises(AssertionError):
            self.check(worktree=outside, cached=False)


if __name__ == "__main__":
    unittest.main()
