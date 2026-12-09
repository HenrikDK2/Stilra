#!/usr/bin/env python3
"""After the lead merges into its branch, surface work that has not started yet.

PostToolUse hook for Bash. Active only for the lead (same detection as
lead-stop-guard.py) and only after a successful `git merge`. Adds context listing
the handoff's queued, deferred and dependency-gated lines so the lead decides
whether the merge unblocked any of them.
"""

import json
from pathlib import Path
import re
import subprocess
import sys

HANDOFF = ".agents/lead-handoff.md"
MERGE = re.compile(r"^git\s+(?:-C\s+\S+\s+)?merge(?![\w-])")
SEGMENTS = re.compile(r"&&|\|\||;|\n")
WAITING = re.compile(
    r"(?i)\b(queued|deferred|not startable|after \S+ merges?|merges? after|"
    r"pending|blocked|follow-?up pass|needs? owner)\b"
)


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def lead_branch(text):
    """Return the first backticked branch in the `## Base` section."""
    base = text.split("## Base", 1)[-1].split("\n## ", 1)[0]
    found = re.search(r"`([^`\s]+)`", base)

    return found.group(1) if found else None


def waiting_lines(text):
    """Return handoff lines that describe work not yet started."""
    return [line.strip()[:200] for line in text.splitlines() if WAITING.search(line)][:20]


def context(event):
    """Return the reminder for a lead merge, or None."""
    if event.get("tool_name") != "Bash":
        return None

    command = event.get("tool_input", {}).get("command", "")
    response = event.get("tool_response") or {}

    merged = any(MERGE.match(part.strip()) for part in SEGMENTS.split(command))

    if not merged or response.get("interrupted"):
        return None

    root = Path(git("rev-parse", "--show-toplevel") or ".")
    handoff = root / HANDOFF

    if not handoff.is_file() or (root / ".target/worker/brief").is_file():
        return None

    text = handoff.read_text(encoding="utf-8")

    if git("branch", "--show-current") != lead_branch(text):
        return None

    lines = "\n".join(f"- {line}" for line in waiting_lines(text)) or "- (none matched)"

    return (
        "Merged into the lead branch. Check for work not yet started (handoff, plans in "
        ".agents/, audit leftovers, worker follow-up reports) whose blockers this merge "
        "removed or whose paths no longer overlap open branches; dispatch what makes sense "
        "now and record it in the handoff. Candidate lines:\n" + lines
    )


def main():
    if reminder := context(json.load(sys.stdin)):
        print(
            json.dumps(
                {
                    "hookSpecificOutput": {
                        "hookEventName": "PostToolUse",
                        "additionalContext": reminder,
                    }
                }
            )
        )


if __name__ == "__main__":
    main()
