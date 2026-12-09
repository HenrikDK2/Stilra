#!/usr/bin/env python3
"""Refuse cloud sessions whose source revision the remote cannot serve.

PreToolUse hook for mcp__claude-code-remote__create_session. A session clones
`source_revision` from the remote; a short, mistyped or unpushed SHA fails there
with ref_not_found after the session is already created. This checks first: a
40-hex SHA must exist locally and be contained in a remote-tracking branch after a
fetch; a branch or tag name must exist on the remote.
"""

import json
import re
import subprocess
import sys

FULL = re.compile(r"[0-9a-f]{40}")


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else None


def refusal(revision):
    """Return why the remote cannot serve this revision, or None."""
    git("fetch", "-q", "origin")

    if FULL.fullmatch(revision):
        if git("cat-file", "-e", f"{revision}^{{commit}}") is None:
            return f"{revision} is not a commit here; it was mistyped or expanded by hand"

        if not git("branch", "-r", "--contains", revision):
            return f"{revision} is not pushed to any origin branch; push it first"

        return None

    if re.fullmatch(r"[0-9a-f]{4,39}", revision):
        full = git("rev-parse", "--verify", "-q", f"{revision}^{{commit}}")

        full = full or "(unknown)"

        return f"short SHA {revision} is refused by the clone; pass the full SHA {full}"

    if not git("ls-remote", "--exit-code", "origin", revision):
        return f"{revision} does not exist on origin"

    return None


def main():
    event = json.load(sys.stdin)
    revision = (event.get("tool_input") or {}).get("source_revision")

    if not revision:
        return

    if reason := refusal(revision.strip()):
        print(
            json.dumps(
                {
                    "hookSpecificOutput": {
                        "hookEventName": "PreToolUse",
                        "permissionDecision": "deny",
                        "permissionDecisionReason": reason
                        + ". Use `git rev-parse origin/<branch>` output verbatim.",
                    }
                }
            )
        )


if __name__ == "__main__":
    main()
