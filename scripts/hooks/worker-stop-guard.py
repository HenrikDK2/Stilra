#!/usr/bin/env python3
"""Keep a briefed worker working until it hands off or names a blocker.

A worker writes its brief checklist (`- [ ]` items) to `.target/worker/brief` when
it starts. While that file exists, ending the turn is refused until
`.target/worker/handoff` holds either `done <sha>` for a pushed, clean HEAD once
every item is `- [x]` or `- [~] <reason>`, `waiting: <question sent to lead>`
(the reply wakes it), or `blocked: <reason>` naming an external blocker the lead
must resolve.
While `.target/worker/waiting` names a live PID (a background gate or journey),
stopping is refused and the refusal names a foreground wait (`tail --pid`):
an ended turn is not reliably woken by the job's exit, so workers stalled.
Sessions without a brief file (lead, owner) are never affected.
"""

import json
import os
from pathlib import Path
import subprocess
import sys


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def waiting_on_job(root):
    """Return the PID .target/worker/waiting names while that process lives, else 0."""
    marker = root / ".target/worker/waiting"

    try:
        pid = int(marker.read_text(encoding="utf-8").split()[0])

        if pid <= 1:
            return 0

        os.kill(pid, 0)
    except (OSError, ValueError, IndexError):
        return 0

    return pid


def gate_passed(root, checklist):
    """True when lint passed on HEAD's clean tree, or the brief waives gates.

    `scripts/checks/lint.py` (run by `just lint` and every `just gate`) writes
    `.target/gate-cache/lint-pass-<tree>` only after a full pass on a clean tree.
    """
    if any(line.lstrip().startswith("- [~] gates:") for line in checklist.splitlines()):
        return True

    tree = git("rev-parse", "HEAD^{tree}")

    for entry in (root / ".target/gate-cache").glob("lint-pass-*"):
        try:
            if json.loads(entry.read_text(encoding="utf-8")).get("tree") == tree:
                return True
        except (OSError, ValueError):
            continue

    return False


def refusal():
    """Return why the worker may not stop yet, or None."""
    root = Path(git("rev-parse", "--show-toplevel") or ".")
    brief = root / ".target/worker/brief"

    if not brief.is_file():
        return None

    # Ending the turn on a running job stalled workers until a lead nudge.
    if pid := waiting_on_job(root):
        return (
            f"Background job {pid} still runs; an ended turn may never wake. Wait in the "
            f"foreground: `timeout 590 tail --pid={pid} -f /dev/null` (Bash timeout 600000), "
            "then read its log."
        )

    handoff = root / ".target/worker/handoff"
    checklist = brief.read_text(encoding="utf-8").strip()

    if not handoff.is_file():
        open_items = "\n".join(line for line in checklist.splitlines() if "- [ ]" in line)

        return (
            f"Brief open:\n{open_items or '(all marked)'}\n"
            "Stop needs .target/worker/handoff: `done <pushed sha>`, `blocked: <decision "
            "needed>` or `waiting: <question sent to lead>`; background job: its PID in "
            ".target/worker/waiting."
        )

    state = handoff.read_text(encoding="utf-8").strip()

    for prefix in ("blocked:", "waiting:"):
        if state.startswith(prefix) and len(state) > len(prefix) + 10:
            return None

    if state.startswith("done "):
        if open_items := [line for line in checklist.splitlines() if "- [ ]" in line]:
            return (
                "Unfinished brief items; do them, or mark `- [~] <why it cannot run here>` "
                "and hand off as `blocked:` if the lead must decide:\n" + "\n".join(open_items)
            )

        sha = git("rev-parse", "--verify", state.split()[1] + "^{commit}")
        upstream = git("rev-parse", "--verify", "@{upstream}")

        if not sha:
            return f"`{state}` names no commit; record the pushed handoff SHA."

        head = git("rev-parse", "HEAD")

        if sha != head:
            return f"Handoff names {sha[:9]}, HEAD is {head[:9]}: write `done {head[:9]}` to it."

        if sha != upstream:
            return "HEAD is not pushed: `git push -u origin HEAD`."

        if git("status", "--porcelain", "--untracked-files=no"):
            return "Tracked changes are uncommitted; commit or revert them before handing off."

        if not gate_passed(root, checklist):
            return (
                "No lint pass recorded for HEAD's clean tree. Run the brief's gates at HEAD "
                "(`scripts/dev/dev just gate --changed` or `just lint` both record it), or "
                "mark `- [~] gates: <why they cannot run here>` in the brief."
            )

        return None

    return (
        "`.target/worker/handoff` must start with `done <sha>`, `blocked: <reason>` "
        "or `waiting: <question sent>`."
    )


def main():
    json.load(sys.stdin)

    if reason := refusal():
        print(json.dumps({"decision": "block", "reason": reason}))


if __name__ == "__main__":
    main()
