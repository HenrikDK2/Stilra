#!/usr/bin/env python3
"""Orchestrator and state store against throwaway repositories: the four fault histories (lost
done message, stalled worker, failed gate, conflicting merge), the auto-merge DAG path, fact
invalidation, byte-stable handoff view, digest bound and the ledger replay.

python3 scripts/dev/test_orchestrate.py   (also run by test-lead-tools.py)
"""

import json
import os
import subprocess
import sys
import time
import unittest

from lead_test_support import DEV, Sandbox, git

sys.path.insert(0, str(DEV))

import orch_core  # noqa: E402
import orch_loop  # noqa: E402
import orch_observe  # noqa: E402
import orch_replay  # noqa: E402
from orch_state import Store, view  # noqa: E402

NOW = 1_800_000_000
DONE = "\n\nWorker-Status: done\nWorker-Gates: lint=0 verdict=0"


class Fleet(Sandbox):
    def push(self, branch, path, text, message, age=60):
        """Commit `path` on `branch` (created from main when new) dated `age` s before NOW."""
        exists = git(self.lead, "ls-remote", "--heads", "origin", branch)
        start = f"origin/{branch}" if exists else "main"
        git(self.lead, "fetch", "-q", "origin")
        git(self.lead, "checkout", "-q", "-B", branch, start)
        (self.lead / path).write_text(text)
        git(self.lead, "add", "-A")
        date = f"@{NOW - age} +0000"
        env = {**os.environ, "GIT_COMMITTER_DATE": date, "GIT_AUTHOR_DATE": date}
        subprocess.run(["git", "commit", "-q", "-m", message], cwd=self.lead, check=True, env=env)
        git(self.lead, "push", "-q", "origin", branch)
        git(self.lead, "checkout", "-q", "main")

        return git(self.lead, "rev-parse", f"origin/{branch}")

    def tasks(self, **tasks):
        with Store(self.lead, now=lambda: NOW - 600) as store:
            for tid, fields in tasks.items():
                store.set_task(tid, **fields)

    def task(self, tid):
        with Store(self.lead) as store:
            return store.tasks[tid]

    def tick(self, now=NOW):
        return orch_loop.tick(self.lead, now=now, runner=False)[0]


class FaultTest(Fleet):
    def test_lost_done_message_is_found_and_relayed_once(self):
        self.tasks(
            PI={"status": "running", "owner": "session_pi", "branch": "worker/pi"},
            PFB3={"status": "running", "owner": "s3", "branch": "worker/pfb3", "notify": "PI"},
        )
        sha = self.push("worker/pfb3", "f.txt", "x\n", "files b" + DONE)
        text = self.tick()

        self.assertIn(f'send_message session_pi "PFB3 done {sha[:8]}', text)
        self.assertIn(f"review PFB3 {sha[:8]}", text)
        self.assertIn("merge --queue worker/pfb3 --tag PFB3", text)
        self.assertEqual(self.task("PFB3")["status"], "review")
        self.assertEqual(self.tick(NOW + 120), "")
        journal = (self.lead / ".target/lead/journal.md").read_text()
        self.assertIn("orchestrate: PFB3 running -> review", journal)

    def test_stalled_worker_reported_once_then_recovers(self):
        self.tasks(TB={"status": "running", "owner": "session_tb", "branch": "worker/tb"})
        self.push("worker/tb", "t.txt", "1\n", "wip portal", age=2 * 3600)
        text = self.tick()

        self.assertIn("TB stalled", text)
        self.assertIn("get_session session_tb", text)
        self.assertEqual(self.tick(NOW + 120), "")
        self.push("worker/tb", "t.txt", "2\n", "more portal", age=0)
        self.assertEqual(self.tick(NOW + 240), "")
        self.assertEqual(self.task("TB")["status"], "running")

    def test_failed_gate_is_sent_back_never_queued(self):
        self.tasks(
            TA={"status": "running", "owner": "s_ta", "branch": "worker/ta", "merge": "auto"}
        )
        sha = self.push(
            "worker/ta",
            "l.txt",
            "x\n",
            "lock\n\nWorker-Status: done\nWorker-Gates: lint=0 verdict=1",
        )
        text = self.tick()

        self.assertIn(f'send_message s_ta "TA: gate verdict=1 failed at {sha[:8]}', text)
        self.assertEqual(self.task("TA")["status"], "failed")
        self.assertFalse((self.lead / ".target/lead/queue.json").exists())

    def test_conflicting_merge_is_sent_back_never_queued(self):
        self.tasks(
            HF={"status": "running", "owner": "s_hf", "branch": "worker/hf", "merge": "auto"}
        )
        self.push("worker/hf", "a.txt", "worker\n", "hdr" + DONE)
        (self.lead / "a.txt").write_text("main moved\n")
        git(self.lead, "commit", "-qam", "main moves")
        git(self.lead, "push", "-q", "origin", "main")
        text = self.tick()

        self.assertIn("conflicts with main; merge origin/main", text)
        self.assertEqual(self.task("HF")["status"], "conflict")
        self.assertFalse((self.lead / ".target/lead/queue.json").exists())


class FlowTest(Fleet):
    def test_auto_merge_queues_then_merged_dispatches_dependant(self):
        self.tasks(
            GB={"status": "running", "owner": "s_gb", "branch": "worker/gb", "merge": "auto"},
            P23={"deps": "GB", "brief": ".target/lead/briefs/p23.yaml"},
        )
        self.push("worker/gb", "g.txt", "x\n", "gate" + DONE)
        cmd = [sys.executable, str(DEV / "orchestrate"), "tick", "--now", str(NOW), "--no-runner"]
        done = subprocess.run(cmd, cwd=self.lead, capture_output=True, text=True)
        queue = json.loads((self.lead / ".target/lead/queue.json").read_text())

        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("nothing for the lead", done.stdout)
        self.assertEqual([(e["branch"], e["state"]) for e in queue], [("worker/gb", "pending")])
        self.assertEqual(self.task("GB")["status"], "queued")
        queue[0]["state"] = "merged"
        (self.lead / ".target/lead/queue.json").write_text(json.dumps(queue))
        text = self.tick(NOW + 120)

        self.assertIn("dispatch P23: create_session (.target/lead/briefs/p23.yaml)", text)
        self.assertIn("archive_session s_gb", text)
        self.assertEqual(self.task("GB")["status"], "merged")

    def test_direct_merge_marks_state_and_archive_rides_with_next_digest(self):
        import lead_journal

        self.tasks(
            RS={"status": "review", "owner": "s_rs", "branch": "worker/rs"},
            AU={"deps": "RS"},
        )
        lead_journal.merged(self.lead, "RS", "RS MERGED abc (x); gate ok")
        text = self.tick()

        self.assertEqual(self.task("RS")["status"], "merged")
        self.assertIn("dispatch AU", text)
        self.assertIn("archive_session s_rs", text)
        self.assertEqual(self.tick(NOW + 60), "")

    def test_ask_and_missing_branch(self):
        self.tasks(
            CD={"status": "running", "owner": "s_cd", "branch": "worker/cd"},
            UI={"status": "running", "owner": "s_ui", "branch": "worker/ui", "started": NOW - 3600},
        )
        self.push(
            "worker/cd", "c.txt", "x\n", "dialogs\n\nWorker-Status: waiting\nWorker-Ask: shell?"
        )
        text = self.tick()

        self.assertIn("CD waiting: shell? -> reply send_message s_cd", text)
        self.assertIn("UI: no branch 1h00m after dispatch; get_session s_ui", text)

    def test_wait_returns_when_a_branch_is_done(self):
        sha = self.push("worker/tc3", "w.txt", "x\n", "tc3" + DONE)
        code, text = orch_loop.wait(self.lead, ["worker/tc3"], {"done"}, 0, 0)

        self.assertEqual((code, text), (0, f"worker/tc3 done {sha[:8]}"))


class StateTest(Fleet):
    def test_view_is_byte_stable_and_order_independent(self):
        fields = {
            "B": {"status": "running", "branch": "worker/b", "deps": "A"},
            "A": {"status": "merged"},
            "C": {"owner": "s_c"},
        }
        self.tasks(**fields)

        with Store(self.lead) as store:
            store.set_fact("rule", "effort medium", decision=True)
            first = view(store.tasks, store.facts)

        with Store(self.lead) as store:
            again = view(store.tasks, store.facts)

        other = self.tmp / "other"
        (other / ".git").mkdir(parents=True)

        with Store(other, now=lambda: 0) as store:
            store.set_fact("rule", "effort medium", decision=True)

            for tid in reversed(list(fields)):
                store.set_task(tid, **fields[tid])

            reordered = view(store.tasks, store.facts)

        self.assertEqual(first, again)
        self.assertEqual(first, reordered)
        self.assertIn("- B running worker/b - deps=A", first)
        self.assertIn("- closed: A", first)

        def regenerate():
            cmd = [sys.executable, str(DEV / "state"), "view", "--handoff"]
            subprocess.run(cmd, cwd=self.lead, check=True, capture_output=True)

            return (self.lead / ".agents/lead-handoff.md").read_bytes()

        once = regenerate()
        self.assertEqual(once, regenerate())
        self.assertIn(b"## Workers\n- B running", once)
        self.assertIn(b"\n\n## Next actions\n0. go\n", once)

    def test_lead_event_sync_commits_generated_workers_and_watch_reads_trailers(self):
        self.tasks(TB={"status": "running", "branch": "worker/tb"})
        self.push("worker/tb", "t.txt", "x\n", "tb\n\nWorker-Status: done\nWorker-Gates: verdict=1")
        first = self.run_tool("lead-event", "--sync")
        second = self.run_tool("lead-event", "--sync")

        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertEqual(
            git(self.lead, "log", "-1", "--format=%s"), "lead: sync Workers from state"
        )
        self.assertEqual(git(self.lead, "status", "--porcelain"), "")
        self.assertIn("handoff unchanged", second.stdout)
        self.assertIn("done GATE-FAIL", self.run_tool("watch.py", "worker/tb").stdout)

    def test_fact_goes_stale_when_cited_blob_changes(self):
        with Store(self.lead, now=lambda: NOW) as store:
            fact = store.set_fact("base", "a is base", source="a.txt")
            store.set_fact("base", "a is base, checked", source="a.txt")

        self.assertEqual(fact["version"], 1)
        (self.lead / "a.txt").write_text("changed\n")
        git(self.lead, "commit", "-qam", "change a")

        with Store(self.lead) as store:
            self.assertEqual(store.facts["base"]["version"], 2)
            self.assertEqual(store.check(), ["base"])
            self.assertIn(
                "## Stale (cited file changed; re-verify)\n- base", view(store.tasks, store.facts)
            )

        events = (self.lead / ".target/lead/state/events.jsonl").read_text().splitlines()
        self.assertEqual(json.loads(events[-1])["field"], "valid")


class UnitTest(unittest.TestCase):
    def test_digest_is_bounded(self):
        items = [orch_core.item(f"k{i}", "T", "x" * 80) for i in range(30)]
        text, rest = orch_core.digest(items, "12-10 10:00Z")

        self.assertLessEqual(len(text.encode()), orch_core.DIGEST_BYTES)
        self.assertTrue(rest)
        self.assertIn(f"+{len(rest)} more", text)

    def test_deferred_items_wait_for_a_waking_one_or_timeout(self):
        archive = [orch_core.item("a", "T", "archive_session s", wake=False)]
        out, memory = orch_core.select(archive, {}, NOW)
        self.assertEqual(out, [])
        out, memory = orch_core.select(archive, memory, NOW + orch_core.DEFER_MAX + 1)
        self.assertEqual([i["key"] for i in out], ["a"])
        self.assertEqual(orch_core.select(archive, memory, NOW + 9999)[0], [])

    def test_legacy_markers_and_trailers(self):
        parse = orch_observe.parse_status
        self.assertEqual(parse("fix\n\ndone 1234")["status"], "done")
        self.assertEqual(parse("x\nblocked: need env")["ask"], "need env")
        self.assertEqual(parse("x")["status"], None)
        found = parse("x\n\nWorker-Status: done\nWorker-Gates: lint=pass, verdict=fail")
        self.assertEqual(found["failed"], ["verdict"])
        prose = "x\n\nWorker-Status: done\nWorker-Gates: lint ok; journey files-picker 3/3"
        self.assertEqual(parse(prose)["failed"], [])
        counts = "x\n\nWorker-Status: done\nWorker-Gates: pilot=20/20 tree=clean stress=15/20(ease)"
        self.assertEqual(parse(counts)["failed"], ["stress"])

    def test_replay_drops_bookkeeping_keeps_work(self):
        path = os.path.join(os.environ.get("TMPDIR", "/tmp"), f"ledger-{os.getpid()}.tsv")
        head = "session\tts\tkind\tmodel\tinput\tcache_read\tcache_write\toutput\tname\tbytes\n"
        rows = []

        for hour, tool in ((0, "ReadNotifications"), (1, "Edit"), (2, "Bash:scripts/dev/watch.py")):
            ts = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime(NOW + hour * 3600))
            rows += [f"s\t{ts}\tuser\t\t\t\t\t\t\t9", f"s\t{ts}\tcall\tm\t1\t1000\t0\t9\ttext\t0"]
            rows += [f"s\t{ts}\ttool_use\t\t\t\t\t\t{tool}\t9"]

        with open(path, "w", encoding="utf-8") as f:
            f.write(head + "\n".join(rows) + "\n")

        self.addCleanup(os.unlink, path)
        turns = orch_replay.load(path)

        self.assertEqual([orch_replay.kind(t) for t in turns], ["book", "work", "book"])
        self.assertEqual(orch_replay.totals(orch_replay.after(turns)), (1, 1, 1010))
        self.assertIn("avoided: turns 67%", orch_replay.report(turns))


if __name__ == "__main__":
    unittest.main()
