"""Claude Code PostToolBatch hook: remind the agent to batch independent tool calls.

Counts consecutive batches holding a single tool call per session. From the third on,
every third one adds a reminder as context. Never blocks; any error is ignored (fail open).
"""

import json
import os
import sys
import tempfile

LIMIT = 3
MSG = (
    "Several single-call turns in a row. Batch independent tool calls in one turn, "
    "and never send a turn only to say a background job is still running; wait for "
    "its notification. Dependent calls may stay separate."
)


def batch_size(data):
    calls = data.get("tool_calls")
    return len(calls) if isinstance(calls, list) and calls else 1


def next_count(count, size):
    return count + 1 if size == 1 else 0


def main():
    data = json.load(sys.stdin)
    sid = "".join(c for c in str(data.get("session_id", "x")) if c.isalnum() or c in "-_")
    path = os.path.join(tempfile.gettempdir(), f"stilra-turn-guard-{sid}")
    try:
        with open(path) as f:
            count = int(f.read() or 0)
    except (OSError, ValueError):
        count = 0
    count = next_count(count, batch_size(data))
    with open(path, "w") as f:
        f.write(str(count))
    if count >= LIMIT and (count - LIMIT) % 3 == 0:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolBatch", "additionalContext": MSG}}))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
