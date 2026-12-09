#!/usr/bin/env python3
"""Test watch.py, lead-event and merge against throwaway git repositories.

python3 scripts/dev/test-lead-tools.py
"""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

DEV = Path(__file__).resolve().parent
REPO = DEV.parents[1]
HANDOFF = (
    "# Lead handoff\n\n## Base\n- Branch `main`\n\n## Workers\n- old line\n\n"
    "## Next actions\n0. go\n"
)


def git(cwd, *args):
    done = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    assert done.returncode == 0, done.stderr

    return done.stdout.strip()


class Sandbox(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.origin = self.tmp / "origin.git"
        self.lead = self.tmp / "lead"
        git(self.tmp, "init", "-q", "--bare", "-b", "main", str(self.origin))
        git(self.tmp, "clone", "-q", str(self.origin), str(self.lead))

        for key, value in (("user.email", "t@t"), ("user.name", "t")):
            git(self.lead, "config", key, value)

        (self.lead / ".agents").mkdir()
        (self.lead / ".agents/lead-handoff.md").write_text(HANDOFF)
        (self.lead / "a.txt").write_text("base\n")
        (self.lead / "scripts/checks").mkdir(parents=True)
        shutil.copy(REPO / "scripts/checks/check-context-budget.py", self.lead / "scripts/checks")
        (self.lead / "docs/workflow").mkdir(parents=True)

        for name in ("AGENTS.md", "docs/workflow/worker.md", "docs/workflow/lead.md"):
            (self.lead / name).write_text("x\n")

        git(self.lead, "add", "-A")
        git(self.lead, "commit", "-q", "-m", "base")
        git(self.lead, "push", "-q", "origin", "main")

    def worker(self, name, path, text, message, date=None):
        git(self.lead, "checkout", "-q", "-b", name, "main")
        (self.lead / path).write_text(text)
        git(self.lead, "add", "-A")
        args = ["commit", "-q", "-m", message] + ([f"--date={date}"] if date else [])
        env = {**os.environ, "GIT_COMMITTER_DATE": date} if date else None
        subprocess.run(["git", *args], cwd=self.lead, check=True, env=env)
        git(self.lead, "push", "-q", "origin", name)
        git(self.lead, "checkout", "-q", "main")
        git(self.lead, "branch", "-q", "-D", name)

    def run_tool(self, script, *args, gate="true", **extra):
        env = {**os.environ, "STILRA_MERGE_GATE": gate, **extra}

        return subprocess.run(
            [sys.executable, str(DEV / script), *args],
            cwd=self.lead,
            capture_output=True,
            text=True,
            env=env,
        )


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
        done = self.run_tool("lead-event", "x" * 700)

        self.assertIn("WARN", done.stdout)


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
        self.assertIn("FA MERGED", (self.lead / ".agents/lead-handoff.md").read_text())
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        self.assertFalse((self.lead / ".target/lead/gating").exists())

    def test_gate_failure_does_not_commit_or_push(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        before = git(self.origin, "rev-parse", "main")
        head = git(self.lead, "rev-parse", "HEAD")
        done = self.run_tool("merge", "worker/a", gate="false")

        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(git(self.origin, "rev-parse", "main"), before)
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), head)
        self.assertIn("a.txt", git(self.lead, "diff", "--cached", "--name-only"))

    def test_gate_runs_on_the_staged_squash(self):
        self.worker("worker/a", "a.txt", "x\n", "fix a")
        gate = "sh -c '! git diff --cached --quiet'"
        done = self.run_tool("merge", "worker/a", gate=gate)

        self.assertEqual(done.returncode, 0, done.stderr + done.stdout)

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
            "known-red: lock/sw, lock/vk", (self.lead / ".agents/lead-handoff.md").read_text()
        )
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))

    def test_unlisted_failure_blocks_with_short_report(self):
        done = self.merge([("software", "lock"), ("vulkan", "files")], ("lock", "sw"))
        lines = done.stdout.splitlines()

        self.assertNotEqual(done.returncode, 0)
        self.assertLessEqual(len(lines), 30)
        self.assertTrue(
            any(l.startswith("UNLISTED files vulkan: AssertionError: files wrong") for l in lines),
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


if __name__ == "__main__":
    unittest.main()
