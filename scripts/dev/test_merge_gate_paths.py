"""Merge gate tests: moved main, tags and flaky recovery (run through test_merge_gate.py)."""

import os
from pathlib import Path
import sys
import unittest

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))
import known_red  # noqa: E402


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


class FlakyTest(Sandbox):
    """A case failing in the parallel run is re-run alone: pass = FLAKY, fail = FAILED."""

    def run_gate(self, rerun, failing=("hdr-brightness",)):
        """Run gate_flaky.recover over a journey log with `failing` cases; rerun = shell body."""
        sys.path.insert(0, str(DEV))
        import gate_flaky

        log = self.tmp / "gate-journey.log"
        log.write_text(
            "".join(f"vulkan {c} FAILED (exit 1), full output j-{c}.log\n" for c in failing)
        )
        script = self.tmp / "rerun.sh"
        script.write_text(f"#!/bin/sh\n{rerun}\n")
        script.chmod(0o755)
        os.environ["STILRA_GATE_RERUN"] = str(script)
        self.addCleanup(os.environ.pop, "STILRA_GATE_RERUN")
        logs = self.tmp / "logs"
        logs.mkdir(exist_ok=True)

        return gate_flaky.recover(log, logs, None, self.tmp), log

    def test_passes_alone_is_flaky_and_hidden_from_known_red(self):
        (passed, flaky, failing), log = self.run_gate("exit 0")

        self.assertEqual((passed, flaky, failing), (True, ["hdr-brightness"], []))
        self.assertIn("FLAKY hdr-brightness (failed in the parallel run", log.read_text())
        self.assertEqual(known_red.failures(log.read_text()), [])

    def test_fails_alone_stays_failed(self):
        (passed, flaky, failing), log = self.run_gate(
            'test "$1" != windows', failing=("windows", "hdr-brightness")
        )

        self.assertEqual((passed, flaky, failing), (False, ["hdr-brightness"], ["windows"]))
        self.assertEqual([i["case"] for i in known_red.failures(log.read_text())], ["windows"])

    def test_summary_names_flaky_and_merge_records_it_in_squash_and_handoff(self):
        script = self.tmp / "gate.sh"
        script.write_text(
            "#!/bin/sh\necho 'gate ok (changed): 9.0 s'\n"
            "echo '  journey  FLAKY          5.0 s  j.log'\n"
            "echo '  flaky (failed in the parallel run, passed alone): journey windows, polkit'\n"
        )
        script.chmod(0o755)
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        done = self.run_tool("merge", "worker/a", gate=str(script))

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)
        self.assertIn("flaky (passed alone): windows, polkit", done.stdout)
        self.assertIn("gate: flaky (passed alone): windows, polkit", git(self.lead, "log", "-2"))
        notes = (self.lead / ".target/lead/journal.md").read_text()
        self.assertIn("flaky (passed alone): windows, polkit", notes)

    def test_summary_render_has_flaky_line(self):
        import gate_summary

        rows = {"journey": (0, 5.0, Path("j.log"), "FLAKY windows")}
        lines, _ = gate_summary.render("ok", "changed", 9.0, [], rows, Path("d.log"))

        self.assertEqual(lines[1].split()[:2], ["journey", "FLAKY"])
        self.assertIn("passed alone): journey windows", lines[2])
