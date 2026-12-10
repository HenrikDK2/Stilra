"""Merge gate tests: moved main, tags and no-tolerance (run through test_merge_gate.py)."""

from pathlib import Path
import sys
import unittest

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))


class MovedMainTest(Sandbox):
    """Main moved during the gate by commits that leave the squash's files alone."""

    GATE_BODY = (
        'echo run >> "$COUNT"\n'
        'test -f "$COUNT.moved" || { touch "$COUNT.moved"; cd "$LEAD" && echo z > z.txt '
        "&& git add z.txt && git commit -qm moved && git push -q origin main; }"
    )
    GATE = f"sh -c '{GATE_BODY.replace(chr(10), '; ')}' _"

    def test_disjoint_move_rebases_and_reruns_lint_only(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        count = self.tmp / "count"
        done = self.run_tool(
            "merge", "worker/a", gate=self.GATE, LEAD=str(self.lead), COUNT=str(count)
        )

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertEqual(len(count.read_text().splitlines()), 2)
        self.assertIn("rebased", done.stdout)
        self.assertEqual((self.lead / "a.txt").read_text(), "x\n")
        self.assertEqual((self.lead / "z.txt").read_text(), "z\n")
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))

    def test_rebased_lint_failure_lands_nothing(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        count = self.tmp / "count"
        script = self.tmp / "gate.sh"
        script.write_text(f'#!/bin/sh\n{self.GATE_BODY}\ntest $(wc -l < "$COUNT") -lt 2\n')
        script.chmod(0o755)
        gate = str(script)
        done = self.run_tool("merge", "worker/a", gate=gate, LEAD=str(self.lead), COUNT=str(count))

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual((self.lead / "a.txt").read_text(), "base\n")
        self.assertIn("lint failed", done.stderr)


class TagTest(Sandbox):
    def test_two_branches_take_two_tags_after_the_branches(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        self.worker("worker/b", "b.txt", "y\n", "fix b")
        done = self.run_tool("merge", "worker/a", "worker/b", "--tag", "TA", "TB")
        notes = (self.lead / ".target/lead/journal.md").read_text()

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertIn("TA MERGED", notes)
        self.assertIn("TB MERGED", notes)

    def test_tag_count_mismatch_rejected_before_any_work(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        self.worker("worker/b", "b.txt", "y\n", "fix b")
        done = self.run_tool("merge", "worker/a", "worker/b", "--tag", "TA")

        self.assertNotEqual(done.returncode, 0)
        self.assertIn("one --tag per branch", done.stderr)
        self.assertFalse((self.lead / ".target/lead/gate-wt").exists())
        self.assertEqual(git(self.lead, "log", "--format=%s", "-1"), "base")


class NoToleranceTest(Sandbox):
    """A failed journey case fails the gate: no re-run alone, no FLAKY pass, nothing landed."""

    def test_gate_has_no_rerun_path(self):
        self.assertFalse((DEV / "gate_flaky.py").exists())
        self.assertNotIn("recover", (DEV / "gate.py").read_text())

    def test_failed_journey_blocks_merge(self):
        script = self.tmp / "gate.sh"
        script.write_text(
            "#!/bin/sh\necho 'gate FAILED (changed): 9.0 s'\n"
            "echo '  journey  FAILED exit 1   5.0 s  j.log'\nexit 1\n"
        )
        script.chmod(0o755)
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        done = self.run_tool("merge", "worker/a", gate=str(script))

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.lead, "log", "--format=%s", "-1"), "base")

    def test_summary_render_marks_failed_journey(self):
        import gate_summary

        log = self.tmp / "j.log"
        log.write_text("journey-boot: windows FAILED: assertion\n")
        rows = {"journey": (1, 5.0, log, "")}
        lines, _ = gate_summary.render("FAILED", "changed", 9.0, [], rows, Path("d.log"))

        self.assertEqual(lines[1].split()[:2], ["journey", "FAILED"])
        self.assertFalse(any("flaky" in line for line in lines))
