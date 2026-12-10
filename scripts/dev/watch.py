#!/usr/bin/env python3
"""One-call watchdog sweep: one line per live worker branch.

    scripts/dev/watch.py [--all] [BRANCH...]

Fetches origin once. Without arguments the `origin/*` branches that are ahead of `origin/main`
and not yet merged (patch-equivalent) are listed when the handoff Workers section names them
(`worker/<name>`) or the tip is under 3 h old; `--all` lists every unmerged branch.
One line of at most 160 B per branch: tip sha, commits ahead, tip age, state, diffstat summary
and tip subject; a `done` branch that conflicts with main reads `done CONFLICT`. A last line
shows pending queue entries (`merge --queue`).
State: the tip's `Worker-Status` trailer (`orch_observe.py`; `done GATE-FAIL` when a
`Worker-Gates` entry failed), else `blocked` for a `blocked:` line, `done` for a `done` marker or
`gates` line, else `working` (age > 30 min: `idle?`). `orchestrate` runs this sweep without the
lead; the lead needs `get_session` only for branches that read `idle?` or have no commits.
"""

import json
from pathlib import Path
import re
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))

from orch_observe import parse_status  # noqa: E402

IDLE_SECONDS = 30 * 60
RECENT_SECONDS = 3 * 3600
LINE_BYTES = 160


def git(*args):
    result = subprocess.run(["git", "--no-pager", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def live_branches():
    """origin branches (without prefix) ahead of main and not patch-equivalent to it."""
    names = git("for-each-ref", "--format=%(refname:strip=3)", "refs/remotes/origin").split()
    live = []

    for name in names:
        if name in {"main", "HEAD"}:
            continue

        if git("rev-list", "--count", f"origin/main..origin/{name}") == "0":
            continue

        if not git("cherry", "origin/main", f"origin/{name}").count("+"):
            continue

        live.append(name)

    return live


def age(seconds):
    if seconds < 3600:
        return f"{seconds // 60}m"

    return f"{seconds // 3600}h{seconds % 3600 // 60:02d}m"


def state(body, seconds):
    """`Worker-Status` trailer (`orch_observe.py`), else the legacy body markers; a done tip with
    a failing `Worker-Gates` entry reads `done GATE-FAIL`."""
    found = parse_status(body)

    if found["status"] == "done" and found["failed"]:
        return "done GATE-FAIL"

    if found["status"] in ("blocked", "waiting", "done"):
        return found["status"]

    return "idle?" if seconds > IDLE_SECONDS else "working"


def conflicts(ref):
    """` CONFLICT` when merging `ref` into origin/main would conflict (merge-tree, no checkout)."""
    done = subprocess.run(
        ["git", "merge-tree", "--write-tree", "origin/main", ref], capture_output=True, text=True
    )

    return " CONFLICT" if done.returncode == 1 else ""


def queue_line():
    """One line for the persistent merge queue (`merge --queue`), "" when it is empty."""
    top = git("rev-parse", "--show-toplevel")

    try:
        entries = json.load(open(f"{top}/.target/lead/queue.json", encoding="utf-8"))
    except (OSError, ValueError):
        return ""

    live = [f"{e['tag']}:{e['state']}" for e in entries if e["state"] in ("pending", "running")]

    return f"merge queue: {' '.join(live)}"[:LINE_BYTES] if live else ""


def line(name):
    ref = f"origin/{name}"
    ahead = git("rev-list", "--count", f"origin/main..{ref}")
    tip = git("log", "-1", "--format=%h%x00%ct%x00%s%x00%b", ref).split("\0")

    if len(tip) < 4:
        return f"{name}: unreadable"

    sha, stamp, subject, body = tip
    seconds = max(0, int(time.time()) - int(stamp))
    stat = git("diff", "--shortstat", f"origin/main...{ref}") or "no diff"
    stat = re.sub(r" files? changed", "f", stat.strip()).replace(" insertions(+)", "+")
    stat = (
        stat.replace(" insertion(+)", "+")
        .replace(" deletions(-)", "-")
        .replace(" deletion(-)", "-")
    )
    flag = conflicts(ref) if state(body, seconds) == "done" else ""
    head = f"{name} {sha} +{ahead} {age(seconds)} {state(body, seconds)}{flag} | {stat} | "

    return (head + subject)[:LINE_BYTES]


def named():
    """`worker/<name>` branches mentioned in the handoff Workers section."""
    top = git("rev-parse", "--show-toplevel")

    try:
        text = open(f"{top}/.agents/lead-handoff.md", encoding="utf-8").read()
    except OSError:
        return set()

    section = text.split("## Workers", 1)[-1].split("\n## ", 1)[0]

    return set(re.findall(r"worker/[\w.-]+", section))


def tip_seconds(name):
    stamp = git("log", "-1", "--format=%ct", f"origin/{name}")

    return time.time() - int(stamp or 0)


def selected(live, everything):
    if everything:
        return live

    listed = named()

    return [n for n in live if n in listed or tip_seconds(n) < RECENT_SECONDS]


def main(argv):
    everything = "--all" in argv
    argv = [name for name in argv if name != "--all"]
    git("fetch", "--quiet", "--prune", "origin")
    names = argv or selected(live_branches(), everything)

    for name in names:
        print(line(name.removeprefix("origin/")))

    if not names:
        print("no live worker branches (--all lists stale ones)")

    if queued := queue_line():
        print(queued)


if __name__ == "__main__":
    main(sys.argv[1:])
