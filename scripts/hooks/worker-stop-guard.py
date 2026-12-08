#!/usr/bin/env python3
"""Keep a briefed worker working until it hands off or names a blocker.

A worker writes its brief checklist (`- [ ]` items) to `.target/worker/brief` when
it starts. While that file exists, ending the turn is refused until
`.target/worker/handoff` holds either `done <sha>` for a pushed, clean HEAD once
every item is `- [x]` or `- [~] <reason>`, or `blocked: <reason>` naming an
external blocker the lead must resolve.
Sessions without a brief file (lead, owner) are never affected.
"""

import json
from pathlib import Path
import subprocess
import sys


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def refusal():
    """Return why the worker may not stop yet, or None."""
    root = Path(git("rev-parse", "--show-toplevel") or ".")
    brief = root / ".target/worker/brief"

    if not brief.is_file():
        return None

    handoff = root / ".target/worker/handoff"
    checklist = brief.read_text(encoding="utf-8").strip()

    if not handoff.is_file():
        return (
            "Your brief is not finished. Continue with the next unchecked item of "
            f".target/worker/brief:\n{checklist}\n"
            "Stop only after writing .target/worker/handoff as `done <pushed sha>` "
            "or `blocked: <external blocker and decision needed>`."
        )

    state = handoff.read_text(encoding="utf-8").strip()

    if state.startswith("blocked:") and len(state) > len("blocked:") + 10:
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

        if sha != git("rev-parse", "HEAD") or sha != upstream:
            return "Handoff SHA must equal HEAD and its pushed upstream: commit, push, update handoff."

        if git("status", "--porcelain", "--untracked-files=no"):
            return "Tracked changes are uncommitted; commit or revert them before handing off."

        return None

    return "`.target/worker/handoff` must start with `done <sha>` or `blocked: <reason>`."


def main():
    json.load(sys.stdin)

    if reason := refusal():
        print(json.dumps({"decision": "block", "reason": reason}))


if __name__ == "__main__":
    main()
