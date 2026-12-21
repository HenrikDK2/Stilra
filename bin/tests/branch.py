"""Round-trip the branch ledger without touching the active worktree."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


class Ledger(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "repo"
        self.root.mkdir()
        self.env = {"PATH": os.environ["PATH"], "HOME": temp.name}
        self.command("git", "init", "-q", "-b", "base")
        source = Path(__file__).resolve().parents[2]
        (self.root / "bin").mkdir()
        for tool in ("agent", "branch", "peek"):
            shutil.copy(source / "bin" / tool, self.root / "bin" / tool)
        harness = source / ".agent-harness"
        self.assertTrue((harness / "bin/branch").is_file(),
                        "run git submodule update --init -- .agent-harness")
        (self.root / ".agent-harness").symlink_to(harness)

    def command(self, *args, cwd=None):
        return subprocess.check_output(
            args, cwd=cwd or self.root, env=self.env, text=True
        )

    def invoke(self, *args):
        return self.command("bin/branch", *args)

    def test_linked_worktree_uses_shared_branch_directory(self):
        self.command("git", "add", "bin")
        self.command("git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
                     "commit", "-qm", "shims")
        linked = self.root.parent / "linked"
        self.command("git", "worktree", "add", "-q", "-b", "topic/a", linked)
        self.invoke("init", "base claim", "cargo check")
        self.command("bin/branch", "init", "topic claim", "cargo test", cwd=linked)
        self.assertEqual(json.loads(self.invoke("status"))["claim"], "base claim")
        topic = json.loads(self.invoke("--branch", "topic/a", "status"))
        self.assertEqual(topic["claim"], "topic claim")
        self.assertFalse((linked / "target").exists())

    def test_peek_forwards_literal_file_and_range(self):
        (self.root / "two lines").write_text("skip\nkeep\n")
        output = self.command("bin/peek", "read", "two lines", "2", "2")
        self.assertIn("keep", output)
        self.assertNotIn("skip", output)

    def test_agent_shim_reads_the_same_range_as_peek(self):
        (self.root / "two lines").write_text("skip\nkeep\n")
        self.assertEqual(self.command("bin/agent", "read", "two lines", "2-2"),
                         self.command("bin/peek", "read", "two lines", "2", "2"))

    def test_control_characters_and_backslashes(self):
        claim = 'a&b "\\test"\t\r\n\x01\n'
        self.invoke("init", claim, "cargo check")
        self.assertEqual(json.loads(self.invoke("status"))["claim"], claim)

    def test_contract_replacement_preserves_rounds(self):
        self.invoke("init", ',"contract":null', "cargo check")
        self.invoke("contract", "fn old(&self) { }", "a", "b")
        self.invoke("round", "r", "REJECT", "replace &self")
        self.invoke("contract", "fn new(&mut self) {}", "a", "b")
        state = json.loads(self.invoke("status"))
        self.assertEqual(state["contract"]["signatures"], "fn new(&mut self) {}")
        self.assertEqual(state["rounds"][0]["summary"], "replace &self")

    def test_multiple_rounds_preserve_literal_summary(self):
        self.invoke("init", ',"rounds":[]', "cargo check")
        summaries = ["&", 'quoted "\\path"\n]}', "tabs\tand\nlines\n"]
        for summary in summaries:
            self.invoke("round", "A&B", "ACCEPT", summary)
        rounds = json.loads(self.invoke("status"))["rounds"]
        self.assertEqual([r["summary"] for r in rounds], summaries)


if __name__ == "__main__":
    unittest.main()
