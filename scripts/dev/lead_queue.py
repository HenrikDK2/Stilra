"""Persistent FIFO merge queue: one merge at a time, survives restarts.

    scripts/dev/merge --queue BRANCH... [--tag TAG...] [--note TEXT] [--message-file F (one branch)]
    scripts/dev/merge --status

State is `.target/lead/queue.json`. `qlock` guards edits; `runner.lock` (flock) is held by the one
process draining the queue, so a second `--queue` only appends and returns. The runner takes the
oldest pending entry, fetches, pre-flights it (`lead_preflight`), then runs the normal single-branch
`merge` in a child process with the built (or `--message-file`) message, and records the outcome.
Entries left `running` by a dead runner return to `pending`. Run it with run_in_background: true.
"""

import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from lead_handoff import ROOT, git
import lead_preflight
import lead_merge

DIR = ".target/lead"
SCRIPT = Path(__file__).resolve().with_name("merge")


def paths():
    base = ROOT / DIR
    base.mkdir(parents=True, exist_ok=True)

    return base / "queue.json", base / "qlock", base / "runner.lock"


class Locked:
    """Exclusive flock on `path`; `wait=False` raises BlockingIOError when held."""

    def __init__(self, path, wait=True):
        self.path, self.wait = path, wait

    def __enter__(self):
        self.fd = os.open(self.path, os.O_RDWR | os.O_CREAT, 0o644)
        fcntl.flock(self.fd, fcntl.LOCK_EX | (0 if self.wait else fcntl.LOCK_NB))

        return self

    def __exit__(self, *_):
        os.close(self.fd)


def load(file):
    try:
        return json.loads(file.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return []


def save(file, entries):
    tmp = file.with_suffix(".tmp")
    tmp.write_text(json.dumps(entries, indent=1), encoding="utf-8")
    os.replace(tmp, file)


def enqueue(branches, tags, note="", message=None, skips=()):
    """Append pending entries; return the queue after the append. `message` (one branch only)
    is the squash commit message, used instead of the one built from the worker commits."""
    file, qlock, _ = paths()

    with Locked(qlock):
        entries = load(file)
        known = {e["branch"] for e in entries if e["state"] in ("pending", "running")}

        for i, branch in enumerate(branches):
            if branch not in known:
                tag = tags[i] if i < len(tags) else branch.split("/")[-1]
                entry = {"branch": branch, "tag": tag, "note": note, "state": "pending"}
                entry.update({"skip": list(skips)} if skips else {})
                entries.append({**entry, "detail": "", **({"message": message} if message else {})})

        save(file, entries)

    return entries


def status_lines():
    file, _, runner = paths()
    entries = load(file)

    try:
        with Locked(runner, wait=False):
            alive = "no runner"
    except BlockingIOError:
        alive = "runner active"

    rows = [
        f"{i + 1} {e['state']:<7} {e['tag']} {e['branch']} {e['detail']}"[:160]
        for i, e in enumerate(entries)
    ]

    return [f"queue: {sum(e['state'] == 'pending' for e in entries)} pending, {alive}", *rows]


def claim():
    """Mark the oldest pending entry running and return it; None (queue drained) otherwise."""
    file, qlock, _ = paths()

    with Locked(qlock):
        entries = load(file)
        entry = next((e for e in entries if e["state"] == "pending"), None)

        if entry:
            entry["state"] = "running"
            save(file, entries)

        return entry


def finish(entry, state, detail):
    file, qlock, _ = paths()

    with Locked(qlock):
        entries = load(file)

        for e in entries:
            if e["branch"] == entry["branch"] and e["state"] == "running":
                e.update(state=state, detail=detail[:120])

        save(file, entries)


def attempt(entry, current, work):
    """Pre-flight then merge one entry; return (state, detail)."""
    branch = entry["branch"]
    git("fetch", "--quiet", "origin", branch, current)
    text = entry.get("message") or lead_preflight.squash_message(branch, current)
    found = lead_preflight.problems(branch, current, text, work)

    if found:
        return "failed", "preflight: " + "; ".join(found)

    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False, encoding="utf-8") as f:
        f.write(text)

    cmd = [sys.executable, str(SCRIPT), branch, "--tag", entry["tag"], "--message-file", f.name]
    cmd += ["--note", entry["note"]] if entry["note"] else []

    for skip in entry.get("skip", []):
        cmd += ["--skip", skip]

    done = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    os.unlink(f.name)
    out = (done.stdout + done.stderr).strip().splitlines()
    last = out[-1] if out else "no output"

    return ("merged" if done.returncode == 0 else "failed"), last


def release_if_idle(lock):
    """Drop the runner lock under `qlock` when nothing is pending (no entry can strand)."""
    file, qlock, _ = paths()

    with Locked(qlock):
        if any(e["state"] == "pending" for e in load(file)):
            return False

        lock.__exit__()

        return True


def drain():
    """Run pending entries FIFO while holding the runner lock; False when a runner is active."""
    file, qlock, runner = paths()
    lock = Locked(runner, wait=False)

    try:
        lock.__enter__()
    except BlockingIOError:
        return False

    try:
        with Locked(qlock):
            entries = load(file)

            for e in entries:
                if e["state"] == "running":  # left by a dead runner
                    e["state"] = "pending"

            save(file, entries)

        current = git("branch", "--show-current")

        while True:
            entry = claim()

            if entry is None:
                if release_if_idle(lock):
                    return True

                continue

            started = time.time()
            work = lead_merge.open_work(git("rev-parse", "HEAD"), False)
            state, detail = attempt(entry, current, work)
            finish(entry, state, detail)
            print(f"{entry['tag']} {state} ({int(time.time() - started)}s): {detail}", flush=True)
    except BaseException:
        lock.__exit__()
        raise


def run(branches, tags, note, message=None, skips=()):
    """`merge --queue`: append, then drain unless another runner already does."""
    enqueue(branches, tags, note, message, skips)

    if not drain():
        print("queued behind the active runner")
        print("\n".join(status_lines()))
