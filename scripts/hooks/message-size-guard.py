#!/usr/bin/env python3
"""Refuse worker messages to the lead over 600 bytes (worker.md Cloud worker).

PreToolUse hook for mcp__claude-code-remote__send_message. Only briefed workers (a
`.target/worker/brief` file at the repository root) are limited; the lead writes to the
owner and workers freely. The report belongs in the handoff commit body, not the message.
"""

import json
import pathlib
import sys

from guard_common import briefed

LIMIT = 600


def main():
    event = json.load(sys.stdin)
    message = str((event.get("tool_input") or {}).get("message") or "")
    size = len(message.encode("utf-8"))

    if size <= LIMIT or not briefed(pathlib.Path(event.get("cwd") or ".")):
        return

    reason = (
        f"Message is {size} B; workers send ≤{LIMIT} B (outcome, sha, decisions). "
        "Put the report in the handoff commit body."
    )
    output = {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": reason,
    }
    print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
