"""Exercise the harness launchers without touching the active worktree."""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


SOURCE = Path(__file__).resolve().parents[2]


class Launchers(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "repo"
        self.root.mkdir()
        self.env = {"PATH": os.environ["PATH"], "HOME": temp.name}
        self.env["AGENT_HARNESS_NO_SYNC"] = "1"
        self.env["GIT_ALLOW_PROTOCOL"] = "file"
        self.command("git", "init", "-q", "-b", "base")
        (self.root / "bin").mkdir()
        for tool in ("agent", "branch"):
            shutil.copy(SOURCE / "bin" / tool, self.root / "bin" / tool)
        harness = SOURCE / ".agent-harness"
        self.assertTrue((harness / "bin/agent").is_file(),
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

    def test_agent_shim_reads_a_literal_file_and_range(self):
        (self.root / "two lines").write_text("skip\nkeep\n")
        output = self.command("bin/agent", "read", "two lines", "2-2")
        self.assertIn("keep", output)
        self.assertNotIn("skip", output)

    def test_session_hooks_use_the_pinned_harness(self):
        agents = json.loads((SOURCE / ".agents/hooks.json").read_text())
        claude = json.loads((SOURCE / ".claude/settings.json").read_text())["hooks"]
        self.env["CLAUDE_PROJECT_DIR"] = str(self.root)
        for event, hook in [
            ("SessionStart", agents["agent-harness-sync"]["SessionStart"][0]),
            ("SubagentStart", claude["SubagentStart"][0]["hooks"][0]),
        ]:
            with self.subTest(event=event):
                output = json.loads(self.command("sh", "-c", hook["command"]))
                self.assertEqual(output["hookSpecificOutput"]["hookEventName"], event)
        session = claude["SessionStart"][0]["hooks"][0]
        self.assertTrue(self.command("sh", "-c", session["command"]).strip())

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
