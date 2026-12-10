#!/usr/bin/env python3
"""Test watch.py, lead-event and merge against throwaway git repositories.

python3 scripts/dev/test-lead-tools.py
"""

import runpy
import subprocess
import sys
import unittest

from lead_test_support import DEV, REPO, Sandbox, git  # noqa: F401
from test_journey_select import CrateGraphTest, ReachTest, SelectionTest  # noqa: F401
from test_lead_queue import JournalTest, MessageTest, QueueTest  # noqa: F401
from test_merge_gate import BatchTest, KnownRedTest, MergeTest  # noqa: F401
from test_token_proof import ModelTest, ProofTest  # noqa: F401
from test_token_ledger import LedgerTest, ReplayTest  # noqa: F401
from test_context_pack import PackTest  # noqa: F401
from test_orchestrate import FaultTest, FlowTest, StateTest, UnitTest  # noqa: F401
from test_transcript_stats import TableTest  # noqa: F401

DigestTest = runpy.run_path(str(REPO / "scripts/hooks/test-result-digest.py"))["DigestTest"]


class ReadToolsTest(unittest.TestCase):
    def run_tool(self, script, *args):
        return subprocess.run(
            [sys.executable, str(DEV / script), *args], cwd=REPO, capture_output=True, text=True
        )

    def test_read_multi_range_one_call(self):
        done = self.run_tool("read.py", "scripts/dev/watch.py:1-2", "scripts/dev/merge:1-1")

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("== scripts/dev/watch.py:1-2", done.stdout)
        self.assertIn("== scripts/dev/merge:1-1", done.stdout)

    def test_read_multi_range_is_bounded(self):
        done = self.run_tool("read.py", *["scripts/dev/watch.py:1-200"] * 4)

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("8 KiB", done.stderr)

    def test_read_single_form_unchanged(self):
        done = self.run_tool("read.py", "scripts/dev/watch.py", "1", "2")

        self.assertEqual(done.stdout.count("\n"), 2)

    def test_explore_hits_with_context_and_cap(self):
        done = self.run_tool("explore.py", "def main", "scripts/dev", "--glob", "*.py")

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("hits in", done.stdout.splitlines()[0])
        self.assertLessEqual(len(done.stdout), 8400)
        self.assertIn("*", done.stdout)

    def test_explore_no_hits_fails(self):
        missing = "zzz_no" + "_such_token_zzz"

        self.assertNotEqual(self.run_tool("explore.py", missing, "scripts").returncode, 0)


class WatchTest(Sandbox):
    def test_lists_live_branches_with_state(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a\n\ngates: lint ok")
        self.worker("worker/b", "b.txt", "y\n", "wip b")
        out = self.run_tool("watch.py").stdout.splitlines()

        self.assertEqual(len(out), 2, out)
        self.assertIn("worker/a", out[0])
        self.assertIn(" done ", out[0])
        self.assertIn(" working ", out[1])

    def test_merged_branch_is_hidden(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        git(self.lead, "fetch", "-q", "origin")
        git(self.lead, "merge", "-q", "--ff-only", "origin/worker/a")
        git(self.lead, "push", "-q", "origin", "main")

        self.assertIn("no live worker branches", self.run_tool("watch.py").stdout)

    def test_stale_unnamed_branches_hidden_unless_all(self):
        old = "2026-12-01T00:00:00"
        self.worker("claude/old", "a.txt", "x\n", "old", date=old)
        self.worker("worker/new", "b.txt", "y\n", "new")
        out = self.run_tool("watch.py").stdout

        self.assertNotIn("claude/old", out)
        self.assertIn("worker/new", out)
        self.assertIn("claude/old", self.run_tool("watch.py", "--all").stdout)

    def test_handoff_named_branch_listed_even_when_old(self):
        self.worker("worker/slow", "a.txt", "x\n", "old", date="2026-12-01T00:00:00")
        path = self.lead / ".agents/lead-handoff.md"
        path.write_text(path.read_text() + "")
        line = "- SL `worker/slow`"
        path.write_text(path.read_text().replace("- old line", f"- old line\n{line}"))

        self.assertIn("worker/slow", self.run_tool("watch.py").stdout)

    def test_line_is_capped(self):
        self.worker("worker/a", "a.txt", "x\n", "s" * 400)

        self.assertLessEqual(max(map(len, self.run_tool("watch.py").stdout.splitlines())), 160)

    def test_blocked_state(self):
        self.worker("worker/a", "a.txt", "x\n", "wip\n\nblocked: need decision")

        self.assertIn(" blocked ", self.run_tool("watch.py").stdout)


class EventTest(Sandbox):
    def test_appends_to_section_commits_and_pushes(self):
        done = self.run_tool("lead-event", "FG dispatched", "--section", "Workers")
        text = (self.lead / ".agents/lead-handoff.md").read_text()

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("- old line\n- FG dispatched\n\n## Next actions", text)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        self.assertEqual(git(self.lead, "status", "--porcelain"), "")

    def test_unknown_section_fails_without_commit(self):
        before = git(self.lead, "rev-parse", "HEAD")
        done = self.run_tool("lead-event", "x", "--section", "Nope")

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), before)

    def test_warns_when_over_budget(self):
        done = self.run_tool("lead-event", "x" * 700, "--commit")

        self.assertIn("WARN", done.stdout)


if __name__ == "__main__":
    unittest.main()
