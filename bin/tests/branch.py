"""Round-trip the branch ledger without touching the active worktree."""

import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


class Ledger(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.script = self.root / "bin" / "branch"
        self.script.parent.mkdir()
        shutil.copy(Path(__file__).parents[1] / "branch", self.script)

    def invoke(self, *args):
        return subprocess.check_output([self.script, *args], text=True)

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
