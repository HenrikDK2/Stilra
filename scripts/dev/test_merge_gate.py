"""Merge gate tests: squash, gate, journey failures, scratch worktree landing."""

import os
import unittest
from pathlib import Path
import sys

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))


class MergeTest(Sandbox):
    def test_merge_pushes_squash_with_report_and_handoff(self):
        trailer = "Co-Authored" + "-By"
        report = f"fix a\n\nroot cause x\n{trailer}: Bot <b@b>\nClaude-Session: s"
        self.worker("worker/a", "a.txt", "x\n", report)
        done = self.run_tool("merge", "worker/a", "--tag", "FA")
        log = git(self.lead, "log", "--format=%B", "-2")

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("root cause x", log)
        self.assertNotIn(trailer, log)
        self.assertIn("FA MERGED", (self.lead / ".target/lead/journal.md").read_text())
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        self.assertFalse((self.lead / ".target/lead/gating").exists())

    def test_gate_failure_does_not_commit_or_push(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        before = git(self.origin, "rev-parse", "main")
        head = git(self.lead, "rev-parse", "HEAD")
        done = self.run_tool("merge", "worker/a", "--in-place", gate="false")

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.origin, "rev-parse", "main"), before)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), head)
        self.assertIn("a.txt", git(self.lead, "diff", "--cached", "--name-only"))

    def test_gate_runs_on_the_staged_squash(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        gate = "sh -c '! git diff --cached --quiet'"
        done = self.run_tool("merge", "worker/a", "--in-place", gate=gate)

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)

    def test_worktree_gate_leaves_lead_tree_clean_and_takes_handoff_commit(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        probe = self.tmp / "probe"
        event = f"{sys.executable} {DEV}/lead-event mid-gate --commit"
        gate = (
            'sh -c \'pwd > "$PROBE"; git diff --quiet HEAD~ && exit 3; '
            'git -C "$LEAD" status --porcelain --untracked-files=no >> "$PROBE"; '
            f'cd "$LEAD" && {event} >> "$PROBE"\''
        )
        done = self.run_tool("merge", "worker/a", gate=gate, LEAD=str(self.lead), PROBE=str(probe))
        seen = probe.read_text().splitlines()

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertTrue(seen[0].endswith(".target/lead/gate-wt"), seen)
        self.assertTrue(seen[1].startswith("handoff"), seen)  # status output absent: tree clean
        text = (self.lead / ".agents/lead-handoff.md").read_text()
        self.assertIn("mid-gate", text)
        self.assertIn("a MERGED", (self.lead / ".target/lead/journal.md").read_text())
        self.assertEqual(git(self.lead, "status", "--porcelain", "--untracked-files=no"), "")
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        self.assertEqual((self.lead / "a.txt").read_text(), "x\n")

    def test_worktree_failure_keeps_lead_untouched_and_squash_in_scratch(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        head = git(self.lead, "rev-parse", "HEAD")
        done = self.run_tool("merge", "worker/a", gate="false")
        scratch = self.lead / ".target/lead/gate-wt"

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), head)
        self.assertEqual(git(self.lead, "status", "--porcelain", "--untracked-files=no"), "")
        self.assertEqual((scratch / "a.txt").read_text(), "x\n")

    def test_worktree_is_reused_and_reset_between_merges(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        self.run_tool("merge", "worker/a", gate="false")
        self.worker("worker/b", "b.txt", "y\n", "fix b")
        done = self.run_tool("merge", "worker/b")

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual((self.lead / "a.txt").read_text(), "base\n")
        self.assertEqual((self.lead / "b.txt").read_text(), "y\n")

    def test_overlapping_commit_during_gate_refuses_to_land(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        gate = "sh -c 'cd \"$LEAD\" && echo z > a.txt && git add a.txt && git commit -qm z'"
        done = self.run_tool("merge", "worker/a", gate=gate, LEAD=str(self.lead))

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("moved beyond handoff", done.stderr)
        self.assertEqual((self.lead / "a.txt").read_text(), "z\n")  # the squash did not land

    def test_message_file_replaces_tip_message(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        note = self.tmp / "message.txt"
        note.write_text("combined report\n\nfirst body\nsecond body\n")
        done = self.run_tool("merge", "worker/a", "--message-file", str(note))

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("second body", git(self.lead, "log", "--format=%B", "-2"))

    def test_conflict_restores_tree(self):
        self.worker("worker/a", "a.txt", "theirs\n", "theirs")
        (self.lead / "a.txt").write_text("ours\n")
        git(self.lead, "commit", "-q", "-am", "ours")
        git(self.lead, "push", "-q", "origin", "main")
        done = self.run_tool("merge", "worker/a")

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("conflict", done.stderr)
        self.assertEqual(git(self.lead, "status", "--porcelain", "--untracked-files=no"), "")
        self.assertEqual((self.lead / "a.txt").read_text(), "ours\n")


class JourneyFailureTest(Sandbox):
    """Any failed gate stage blocks the merge; there is no tolerated-red list."""

    def gate(self, journey, code):
        script = self.tmp / "gate.sh"
        script.write_text(
            f"#!/bin/sh\necho 'gate {'FAILED' if code else 'ok'} (changed): 1.0 s'\n"
            "echo '  lint     ok                1.0 s  l.log'\n"
            f"echo '  journey  {journey:14} 5.0 s  j.log'\n"
            f"exit {code}\n"
        )
        script.chmod(0o755)

        return str(script)

    def test_failed_journey_blocks_and_nothing_lands(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        done = self.run_tool("merge", "worker/a", gate=self.gate("FAILED exit 1", 1))

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("journey  FAILED", done.stdout)
        self.assertEqual(git(self.lead, "log", "--format=%s", "-1"), "base")

    def test_green_gate_lands(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        done = self.run_tool("merge", "worker/a", gate=self.gate("ok", 0))

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))


class BatchTest(Sandbox):
    """`merge A B C`: one squash commit per branch, one gate run, bisect by branch."""

    GATE = "sh -c 'echo run >> \"$COUNT\"; test ! -f b.txt'"

    def batch(self, *names, gate=None, extra=()):
        for name in names:
            self.worker(f"worker/{name}", f"{name}.txt", f"{name}\n", f"add {name}")

        count = self.tmp / "count"
        branches = [f"worker/{name}" for name in names]
        done = self.run_tool("merge", *branches, *extra, gate=gate or self.GATE, COUNT=str(count))
        runs = len(count.read_text().split()) if count.exists() else 0

        return done, runs

    def subjects(self):
        return git(self.lead, "log", "--format=%s", "--no-merges", "-6").splitlines()

    def test_three_branches_one_gate_run_three_commits(self):
        done, runs = self.batch("a", "c", "d")
        notes = (self.lead / ".target/lead/journal.md").read_text()

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertEqual(runs, 1)
        self.assertEqual(
            [s for s in self.subjects() if s.startswith("add")], ["add d", "add c", "add a"]
        )
        self.assertEqual(notes.count(" MERGED "), 3)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))

    def test_failing_branch_isolated_others_land(self):
        done, runs = self.batch("a", "b", "c")
        tree = git(self.lead, "ls-tree", "--name-only", "-r", "HEAD").split()

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(runs, 4)
        self.assertIn("FAILED worker/b", done.stdout)
        self.assertIn("worker/b", done.stderr)
        self.assertTrue({"a.txt", "c.txt"} <= set(tree) and "b.txt" not in tree, tree)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        origin_tree = git(self.origin, "ls-tree", "--name-only", "-r", "main").split()
        self.assertNotIn("b.txt", origin_tree)
        self.assertEqual(git(self.lead, "status", "--porcelain", "--untracked-files=no"), "")

    def test_failing_last_and_first_branch(self):
        done, runs = self.batch("a", "c", "b")

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(runs, 3)
        self.assertEqual(
            sorted(
                p
                for p in git(self.origin, "ls-tree", "--name-only", "main").split()
                if p[1:] == ".txt"
            ),
            ["a.txt", "c.txt"],
        )

    def test_all_failing_lands_nothing(self):
        head = git(self.origin, "rev-parse", "main")
        done, _ = self.batch("b", gate="false")

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.origin, "rev-parse", "main"), head)

    def test_conflicting_branch_skipped_others_land(self):
        self.worker("worker/p", "a.txt", "p\n", "p edits a")
        self.worker("worker/q", "a.txt", "q\n", "q edits a")
        done, runs = self.batch("c", extra=("worker/p", "worker/q"))

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("conflict", done.stderr)
        self.assertEqual(runs, 1)
        self.assertTrue((self.lead / "c.txt").exists())
        self.assertEqual((self.lead / "a.txt").read_text(), "p\n")

    def test_tags_per_branch_in_order(self):
        done, _ = self.batch("a", "c", extra=("--tag", "AA", "--tag", "CC"))
        notes = (self.lead / ".target/lead/journal.md").read_text()

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("AA MERGED", notes)
        self.assertIn("CC MERGED", notes)


from test_merge_gate_paths import MovedMainTest, NoToleranceTest, TagTest  # noqa: E402,F401


if __name__ == "__main__":
    unittest.main()
