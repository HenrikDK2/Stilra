"""Tests for the lead journal, squash message build, pre-flight and the persistent merge queue."""

import json
import subprocess
import sys

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))

import lead_journal  # noqa: E402
import lead_queue  # noqa: E402

FAKE_PATHS = """import sys
print("journey selection: x", file=sys.stderr)
for p in sys.argv[1:]:
    if p.startswith("newcrate/"):
        print(f"{p} has no entry in journey-paths.toml", file=sys.stderr)
"""


class JournalTest(Sandbox):
    def test_default_event_goes_to_journal_without_commit(self):
        before = git(self.lead, "rev-parse", "HEAD")
        done = self.run_tool("lead-event", "FG dispatched $(touch pwned)")
        journal = (self.lead / lead_journal.PATH).read_text()

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("FG dispatched $(touch pwned)", journal)
        self.assertFalse((self.lead / "pwned").exists())
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), before)
        self.assertEqual(git(self.lead, "status", "--porcelain"), "")

    def test_stdin_text_and_commit_mode_journals_too(self):
        done = subprocess.run(
            [sys.executable, str(DEV / "lead-event"), "--file", "-"],
            cwd=self.lead,
            input="from stdin\n",
            capture_output=True,
            text=True,
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        self.run_tool("lead-event", "milestone", "--commit")
        journal = (self.lead / lead_journal.PATH).read_text()

        self.assertIn("from stdin", journal)
        self.assertIn("handoff", journal)
        self.assertIn("- milestone", (self.lead / ".agents/lead-handoff.md").read_text())

    def test_journal_does_not_count_against_handoff_budget(self):
        for _ in range(30):
            self.run_tool("lead-event", "x" * 500)

        self.assertNotIn("WARN", self.run_tool("lead-event", "y", "--commit").stdout)

    def test_tail_keeps_newest_whole_lines_within_limit(self):
        for number in range(40):
            lead_journal.append(self.lead, f"event {number}")

        tail = lead_journal.tail(self.lead, 200).splitlines()

        self.assertLessEqual(len("\n".join(tail)), 200)
        self.assertTrue(tail[-1].endswith("event 39"))


class MessageTest(Sandbox):
    def branch(self, name, commits, merge_tip=False):
        git(self.lead, "checkout", "-q", "-b", name, "main")

        for index, text in enumerate(commits):
            (self.lead / f"f{index}.txt").write_text(f"{index}\n")
            git(self.lead, "add", "-A")
            git(self.lead, "commit", "-q", "-m", text)

        if merge_tip:
            git(self.lead, "checkout", "-q", "-b", "side", "main")
            (self.lead / "side.txt").write_text("s\n")
            git(self.lead, "add", "-A")
            git(self.lead, "commit", "-q", "-m", "side")
            git(self.lead, "checkout", "-q", "main")
            git(self.lead, "merge", "-q", "--ff-only", "side")
            git(self.lead, "push", "-q", "origin", "main")
            git(self.lead, "checkout", "-q", name)
            git(self.lead, "merge", "-q", "--no-ff", "-m", "Merge main into worker", "main")

        git(self.lead, "push", "-q", "origin", name)
        git(self.lead, "checkout", "-q", "main")

    def message(self, name):
        code = (
            f"import sys; sys.path.insert(0, {str(DEV)!r}); import lead_preflight as p; "
            f"sys.stdout.write(p.squash_message({name!r}, 'main'))"
        )
        done = subprocess.run(
            [sys.executable, "-c", code], cwd=self.lead, capture_output=True, text=True
        )
        self.assertEqual(done.returncode, 0, done.stderr)

        return done.stdout

    def test_merge_tip_and_trailers_are_skipped_all_commits_listed(self):
        self.branch(
            "worker/m",
            [
                "first change\n\nPerf-doc: not generic\nClaude-Session: https://claude.ai/code/s1",
                "second change\n\nbody\n\n"
                + "Co-Authored"
                + "-By: Tool <x@y>\nhttps://claude.ai/code/s2",
            ],
            merge_tip=True,
        )
        text = self.message("worker/m")

        self.assertTrue(text.startswith("second change"), text)
        self.assertNotIn("Merge main", text)
        self.assertNotIn("Tool <", text)
        self.assertNotIn("claude.ai", text)
        self.assertIn("- first change", text)
        self.assertIn("Perf-doc: not generic", text)

    def test_single_commit_message_is_unchanged_minus_trailers(self):
        self.branch("worker/s", ["only\n\nbody\n\nClaude-Session: https://claude.ai/code/s"])

        self.assertEqual(self.message("worker/s"), "only\n\nbody\n")


class QueueTest(MessageTest):
    def setUp(self):
        super().setUp()
        (self.lead / "scripts/journey").mkdir(parents=True)
        (self.lead / "scripts/journey/journey_paths.py").write_text(FAKE_PATHS)
        git(self.lead, "add", "-A")
        git(self.lead, "commit", "-q", "-m", "paths")
        git(self.lead, "push", "-q", "origin", "main")

    def queue(self, *args):
        return self.run_tool("merge", *args)

    def test_dry_run_clean_conflicting_and_unmapped(self):
        self.branch("worker/clean", ["clean work"])
        git(self.lead, "checkout", "-q", "-b", "worker/clash", "main")
        (self.lead / "a.txt").write_text("theirs\n")
        git(self.lead, "commit", "-qam", "clash")
        git(self.lead, "push", "-q", "origin", "worker/clash")
        git(self.lead, "checkout", "-q", "main")
        (self.lead / "a.txt").write_text("ours\n")
        git(self.lead, "commit", "-qam", "main edit")
        git(self.lead, "push", "-q", "origin", "main")
        git(self.lead, "checkout", "-q", "-b", "worker/new", "main")
        (self.lead / "newcrate").mkdir()
        (self.lead / "newcrate/x.rs").write_text("x\n")
        git(self.lead, "add", "-A")
        git(self.lead, "commit", "-qm", "new crate")
        git(self.lead, "push", "-q", "origin", "worker/new")
        git(self.lead, "checkout", "-q", "main")

        branches = ["worker/clean", "worker/clash", "worker/new"]
        done = self.queue("--queue", *branches, "--tag", "C", "X", "N")
        status = self.queue("--status").stdout.splitlines()

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("C merged", done.stdout)
        self.assertIn("X failed", done.stdout)
        self.assertIn("conflicts with main: a.txt", done.stdout)
        self.assertIn("journey path map", done.stdout)
        self.assertEqual(status[0], "queue: 0 pending, no runner")
        self.assertEqual([row.split()[1] for row in status[1:]], ["merged", "failed", "failed"])
        self.assertTrue((self.lead / "f0.txt").exists())
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))

    def test_queue_uses_message_file_and_never_grows_the_handoff(self):
        self.branch("worker/rs", ["tip subject"])
        handoff = (self.lead / ".agents/lead-handoff.md").read_bytes()
        message = self.tmp / "msg.txt"
        message.write_text("RS: chosen subject\n\nchosen body\n")
        done = self.queue("--queue", "worker/rs", "--tag", "RS", "--message-file", str(message))

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(git(self.lead, "log", "-1", "--format=%s"), "RS: chosen subject")
        self.assertEqual((self.lead / ".agents/lead-handoff.md").read_bytes(), handoff)
        self.assertIn("RS MERGED", (self.lead / lead_journal.PATH).read_text())
        self.assertEqual(git(self.lead, "rev-parse", "HEAD"), git(self.origin, "rev-parse", "main"))
        several = self.queue("--queue", "worker/a", "worker/b", "--message-file", str(message))
        self.assertIn("several branches", several.stderr)

    def test_queue_keeps_the_skipped_gate_stages(self):
        self.branch("worker/sk", ["sk work"])
        done = self.queue("--queue", "worker/sk", "--tag", "SK", "--skip", "journey")
        file, _, _ = self.paths()

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(json.loads(file.read_text())[-1]["skip"], ["journey"])

    def test_second_queue_call_only_appends_while_a_runner_holds_the_lock(self):
        self.branch("worker/a", ["a work"])
        _, _, runner = self.paths()

        with lead_queue.Locked(runner):
            done = self.queue("--queue", "worker/a", "--tag", "A")

        self.assertIn("queued behind the active runner", done.stdout)
        self.assertEqual(json.loads(self.qfile().read_text())[0]["state"], "pending")
        self.assertEqual(self.queue("--queue", "worker/a").returncode, 0)
        self.assertEqual(json.loads(self.qfile().read_text())[0]["state"], "merged")

    def test_running_entry_of_a_dead_runner_is_retried_not_duplicated(self):
        self.branch("worker/a", ["a work"])
        self.qfile().write_text(
            json.dumps([{"branch": "worker/a", "tag": "A", "note": "", "state": "running"}])
        )
        done = self.queue("--queue", "worker/a")
        entries = json.loads(self.qfile().read_text())

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual([e["state"] for e in entries], ["merged"])

    def paths(self):
        base = self.lead / ".target/lead"
        base.mkdir(parents=True, exist_ok=True)

        return base / "queue.json", base / "qlock", base / "runner.lock"

    def qfile(self):
        return self.paths()[0]
