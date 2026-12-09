#!/usr/bin/env python3
"""One-call watchdog sweep: one line per live worker branch.

    scripts/dev/watch.py [BRANCH...]

Fetches origin once. Without arguments every `origin/*` branch other than `main` that is ahead
of `origin/main` and not yet merged (patch-equivalent) is listed. Per branch: tip sha, commits
ahead, tip age, state, diffstat summary and tip subject. State: `blocked` when the tip body
carries `blocked:`, `done` when it carries a handoff `done` marker or a `gates` line (the
worker report), else `working` (age > 30 min: `idle?`). The lead needs `get_session` only for
branches that read `idle?` or have no commits yet.
"""

import re
import subprocess
import sys
import time

IDLE_SECONDS = 30 * 60
DONE = re.compile(r"(?im)^(?:done\b|gates?\b)")
BLOCKED = re.compile(r"(?im)^blocked:")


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
    if BLOCKED.search(body):
        return "blocked"

    if DONE.search(body):
        return "done"

    return "idle?" if seconds > IDLE_SECONDS else "working"


def line(name):
    ref = f"origin/{name}"
    ahead = git("rev-list", "--count", f"origin/main..{ref}")
    tip = git("log", "-1", "--format=%h%x00%ct%x00%s%x00%b", ref).split("\0")

    if len(tip) < 4:
        return f"{name}: unreadable"

    sha, stamp, subject, body = tip
    seconds = max(0, int(time.time()) - int(stamp))
    stat = git("diff", "--shortstat", f"origin/main...{ref}") or "no diff"

    return (
        f"{name} {sha} +{ahead} {age(seconds)} {state(body, seconds)} | "
        f"{stat.strip()} | {subject[:70]}"
    )


def main(argv):
    git("fetch", "--quiet", "--prune", "origin")
    names = argv or live_branches()

    for name in names:
        print(line(name.removeprefix("origin/")))

    if not names:
        print("no live worker branches")


if __name__ == "__main__":
    main(sys.argv[1:])
