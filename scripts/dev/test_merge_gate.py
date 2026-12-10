"""Merge gate tests: squash, gate, known-red list, scratch worktree landing."""

import os
import unittest
from pathlib import Path
import sys

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))
import known_red  # noqa: E402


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


class KnownRedTest(Sandbox):
    """Merge gate with a stub gate printing the real gate's summary rows and journey log."""

    def stub(self, failures):
        """Gate stub: journey fails with `failures` [(renderer, case)]; none = green journey."""
        log = self.tmp / "gate-journey.log"
        lines = []

        for renderer, case in failures:
            lines += [
                "AssertionError: " + f"{case} wrong",
                f"{renderer} {case} FAILED (exit 1), full output j-{case}.log",
            ]

        log.write_text("\n".join(lines) + "\n")
        state = "FAILED exit 1" if failures else "ok"
        script = self.tmp / "gate.sh"
        script.write_text(
            f"#!/bin/sh\necho 'gate {'FAILED' if failures else 'ok'} (changed): 1.0 s'\n"
            "echo '  lint     ok                1.0 s  l.log'\n"
            f"echo '  journey  {state:14} 5.0 s  {log}'\n"
            f"exit {1 if failures else 0}\n"
        )
        script.chmod(0o755)

        return str(script)

    def red(self, *entries, expires="2999-01-01"):
        text = "".join(
            f'[[red]]\njourney = "{c}"\nrenderer = "{r}"\nsha = "abc"\nreason = "t"\n'
            f'owner = "T"\nexpires = "{expires}"\n'
            for c, r in entries
        )
        path = self.tmp / "known-red.toml"
        path.write_text(text)

        return {"STILRA_KNOWN_RED": str(path)}

    def merge(self, failures, *entries, **kw):
        self.worker("worker/a", "a.txt", "x\n", "fix a")

        return self.run_tool(
            "merge", "worker/a", gate=self.stub(failures), **self.red(*entries, **kw)
        )

    def test_listed_failures_commit_and_are_noted(self):
        done = self.merge(
            [("software", "lock"), ("vulkan", "lock")], ("lock", "sw"), ("lock", "vk")
        )

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertIn("known-red failed (2): lock/sw, lock/vk", done.stdout)
        self.assertIn(
            "known-red: lock/sw, lock/vk", (self.lead / ".target/lead/journal.md").read_text()
        )
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))

    def test_unlisted_failure_blocks_with_short_report(self):
        done = self.merge([("software", "lock"), ("vulkan", "files")], ("lock", "sw"))
        lines = done.stdout.splitlines()

        self.assertNotEqual(done.returncode, 0)
        self.assertLessEqual(len(lines), 30)
        self.assertTrue(
            any(
                l.strip().startswith("UNLISTED files vulkan: AssertionError: files wrong")
                for l in lines
            ),
            lines,
        )
        self.assertIn("j-files.log", done.stdout)
        self.assertNotIn("UNLISTED lock", done.stdout)
        self.assertEqual(git(self.lead, "log", "--format=%s", "-1"), "base")

    def test_stale_entry_reported_on_pass(self):
        done = self.merge([("software", "lock")], ("lock", "sw"), ("terminal", "sw"))

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("STALE (passed; remove from known-red.toml): terminal/sw", done.stdout)

    def test_stale_reported_on_green_gate(self):
        done = self.merge([], ("lock", "sw"))

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("STALE", done.stdout)

    def test_expired_entry_blocks_before_gate(self):
        head = git(self.origin, "rev-parse", "main")
        done = self.merge([], ("lock", "sw"), expires="2000-01-01")

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("expired", done.stderr)
        self.assertNotIn("gate", done.stdout)
        self.assertEqual(git(self.origin, "rev-parse", "main"), head)

    def test_expired_entry_does_not_excuse_failure(self):
        done = self.merge([("software", "lock")], ("lock", "sw"), expires="2000-01-01")

        self.assertNotEqual(done.returncode, 0)

    def test_non_journey_failure_blocks_even_with_listed_journey(self):
        script = self.tmp / "g.sh"
        script.write_text(
            "#!/bin/sh\necho 'gate FAILED (changed): 1 s'\n"
            "echo '  lint     FAILED exit 1  1.0 s  l.log'\nexit 1\n"
        )
        script.chmod(0o755)
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        done = self.run_tool("merge", "worker/a", gate=str(script), **self.red(("lock", "sw")))

        self.assertNotEqual(done.returncode, 0)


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


from test_merge_gate_paths import FlakyTest, MovedMainTest, TagTest  # noqa: E402,F401


if __name__ == "__main__":
    unittest.main()
