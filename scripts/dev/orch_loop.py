"""Lead orchestrator: poll branches, advance the task DAG, wake the lead only with a digest.

    scripts/dev/orchestrate run [--interval S] [--hours H]   (run_in_background: true)
    scripts/dev/orchestrate tick [--no-fetch]                 (one pass; prints the digest, if any)
    scripts/dev/orchestrate wait BRANCH... [--until done,blocked] [--interval S] [--hours H]
    scripts/dev/orchestrate replay LEDGER.tsv                 (lead turns/tokens before/after)

`run` exits (re-invoking the lead) only when a digest item needs the model: a review, an ask,
a relay to send, a stall, a failed gate or merge, a conflict, a dispatch whose deps merged; or
when no task is live; or after H hours (heartbeat). Every state change is journaled
(`.target/lead/journal.md`) and versioned (`state/events.jsonl`) without a model turn.
`wait` is the same mechanism for a worker or integrator session: it exits when one of the
branches declares a listed status, so dependants learn of `done` without a lead relay.
Fail safe: it never merges, pushes or deletes; it only queues `merge=auto` tasks into the
existing merge queue, whose runner applies the normal pre-flight and gate.
"""

import argparse
import os
from pathlib import Path
import subprocess
import sys
import time

import orch_core
import orch_observe
from orch_state import TERMINAL, Store, default_root

STATE_DIR = ".target/lead/state"


def enqueue(root, branch, tid, runner):
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import lead_queue

    lead_queue.enqueue([branch], [tid], "orchestrate")

    if runner:
        merge = Path(__file__).resolve().with_name("merge")
        log = open(root / ".target/lead/queue-runner.log", "a", encoding="utf-8")
        cmd = [sys.executable, str(merge), "--queue", branch, "--tag", tid]
        subprocess.Popen(cmd, cwd=root, stdout=log, stderr=log, start_new_session=True)


def journal(root, line):
    import lead_journal

    lead_journal.append(root, line)


def tick(root, now=None, fetch=True, runner=True):
    """One pass; return the digest text ("" when nothing needs the lead) and the live count."""
    now = int(now if now is not None else time.time())

    with Store(root, now=lambda: now) as store:
        live = {
            tid: t
            for tid, t in store.tasks.items()
            if t["status"] not in TERMINAL and t["status"] != "planned" and t.get("branch")
        }
        branches = [t["branch"] for t in live.values()]
        present = orch_observe.fetch(root, branches) if fetch and branches else set(branches)
        observed = {
            tid: found
            for tid, t in live.items()
            if t["branch"] in present and (found := orch_observe.observe(root, t["branch"]))
        }
        queue = orch_observe.queue_entries(root)
        updates, items, actions = orch_core.step(store.tasks, observed, queue, now)

        for tid, fields in sorted(updates.items()):
            old = store.tasks[tid]["status"]
            store.set_task(tid, by="orchestrate", **fields)
            new = store.tasks[tid]["status"]

            if new != old:
                sha = orch_core.short(store.tasks[tid].get("sha"))
                journal(root, f"orchestrate: {tid} {old} -> {new} {sha}")

        for _, branch, tid in actions:
            enqueue(root, branch, tid, runner)
            journal(root, f"orchestrate: {tid} queued {branch} (merge=auto)")

        selected, memory = orch_core.select(items, store.load("orchestrator.json"), now)
        store.save("orchestrator.json", memory)
        alive = sum(t["status"] not in TERMINAL for t in store.tasks.values())

    if not selected:
        return "", alive

    stamp = time.strftime("%m-%d %H:%MZ", time.gmtime(now))
    text, rest = orch_core.digest(selected, stamp)
    (root / STATE_DIR / "digest-full.txt").write_text("\n".join(rest) + "\n", encoding="utf-8")

    return text, alive


def run(root, interval, hours, runner=True):
    deadline = time.time() + hours * 3600

    while True:
        text, alive = tick(root, runner=runner)

        if text:
            return text

        if not alive:
            return "orchestrate: no live tasks; idle (restart after the next dispatch)"

        if time.time() > deadline:
            return f"orchestrate: heartbeat, {alive} live task(s), nothing needs the lead; re-run"

        time.sleep(interval)


def wait(root, branches, until, interval, hours):
    deadline = time.time() + hours * 3600

    while True:
        orch_observe.fetch(root, branches)

        for branch in branches:
            seen = orch_observe.observe(root, branch)

            if seen and seen["status"] in until:
                return 0, f"{branch} {seen['status']} {seen['sha'][:8]} {seen['ask']}".strip()

        if time.time() > deadline:
            return 3, f"wait: timeout after {hours} h; nothing in {','.join(sorted(until))}"

        time.sleep(interval)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    runner = sub.add_parser("run")
    runner.add_argument("--interval", type=int, default=120)
    runner.add_argument("--hours", type=float, default=6)
    runner.add_argument("--no-runner", action="store_true", help="queue only; start no merge")
    once = sub.add_parser("tick")
    once.add_argument("--no-fetch", action="store_true")
    once.add_argument("--no-runner", action="store_true")
    once.add_argument("--now", type=int, help=argparse.SUPPRESS)
    waiter = sub.add_parser("wait")
    waiter.add_argument("branches", nargs="+")
    waiter.add_argument("--until", default="done,blocked,waiting")
    waiter.add_argument("--interval", type=int, default=120)
    waiter.add_argument("--hours", type=float, default=6)
    sub.add_parser("replay").add_argument("ledger")
    args = parser.parse_args(argv)
    root = default_root()
    os.chdir(root)

    if args.cmd == "run":
        print(run(root, args.interval, args.hours, not args.no_runner))
    elif args.cmd == "tick":
        text, alive = tick(root, args.now, not args.no_fetch, not args.no_runner)
        print(text or f"orchestrate: nothing for the lead ({alive} live)")
    elif args.cmd == "wait":
        code, text = wait(
            root, args.branches, set(args.until.split(",")), args.interval, args.hours
        )
        print(text)
        sys.exit(code)
    else:
        import orch_replay

        print(orch_replay.report(orch_replay.load(args.ledger)))
