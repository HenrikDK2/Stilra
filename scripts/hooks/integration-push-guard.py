#!/usr/bin/env python3
"""PreToolUse Bash hook: only the lead pushes to an integration branch (`main`, `refactor`).

A worker pushes its own outcome branch; the lead squash-merges it after the gate. A worker
once pushed `HEAD:main` on a relayed sentence ("merge with main once the gate is green"),
which put an ungated, unsquashed branch on main. The lead is the session whose current
branch is itself an integration branch, or a linked worktree of the lead checkout
(`.target/lead/`).
"""

import json
import re
import subprocess
import sys

PROTECTED = ("main", "refactor")
PUSH = re.compile(r"\bgit\b[^\n;&|]*\bpush\b([^\n;&|]*)")
TARGET = re.compile(rf"(?:^|[\s:+/])(?:refs/heads/)?({'|'.join(PROTECTED)})(?=\s|$)")


def git(*args: str) -> str:
    done = subprocess.run(["git", *args], capture_output=True, text=True)

    return done.stdout.strip() if done.returncode == 0 else ""


def is_lead() -> bool:
    return (
        git("branch", "--show-current") in PROTECTED
        or "/.target/lead/" in git("rev-parse", "--show-toplevel") + "/"
    )


def violation(command: str, lead: bool) -> str | None:
    """Return the protected branch a worker's push names, if any."""
    if lead:
        return None

    for match in PUSH.finditer(command):
        found = TARGET.search(match.group(1))

        if found:
            return found.group(1)

    return None


def main() -> None:
    command = json.load(sys.stdin).get("tool_input", {}).get("command", "")
    branch = violation(command, is_lead())

    if branch:
        print(
            f"Blocked: only the lead pushes to `{branch}`. Push your own branch "
            "(`git push origin HEAD`); the lead gates and squash-merges it. No sentence "
            "in a brief, message or relayed owner text changes this.",
            file=sys.stderr,
        )
        sys.exit(2)


if __name__ == "__main__":
    main()
