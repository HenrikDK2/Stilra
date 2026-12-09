#!/usr/bin/env python3
"""PreCompact hook: tell the compaction summary what to keep, so it stays short.

A long summary is re-read on every later call (about 18K tokens for the lead, which costs
~$0.40 to write and ~$0.02 per call to carry). The lead's state also lives in
`.agents/lead-handoff.md` (re-injected by SessionStart) and in git; a worker's lives in
`.target/worker/brief`, its commits and the handoff body. The summary only needs the rest.
Prints plain text, which Claude Code adds to the compaction instructions.
"""

import json
from pathlib import Path
import subprocess
import sys

LEAD = (
    "Compaction summary for the lead, at most 6000 tokens. Keep: the last owner message "
    "verbatim; open owner asks and rulings not yet in the handoff; the worker table "
    "(name, session id, branch, state, what it waits on); pending merges and running gates "
    "with log paths; decisions made since the last handoff update; the next action. Drop: "
    "tool outputs, file contents, logs, diffs, resolved discussion, and anything recoverable "
    "from .agents/lead-handoff.md or git log (both are re-read after compaction)."
)
WORKER = (
    "Compaction summary for a worker, at most 4000 tokens. Keep: the goal and acceptance "
    "items (state of each from .target/worker/brief), files changed and why, failing checks "
    "with their root cause or best hypothesis, commands that reproduce them, the next step. "
    "Drop: tool outputs, file contents, logs and diffs (reread them), and anything already "
    "in a pushed commit body."
)


def git(*args):
    done = subprocess.run(["git", *args], capture_output=True, text=True)

    return done.stdout.strip() if done.returncode == 0 else ""


def role(root):
    if (root / ".target/worker/brief").is_file():
        return WORKER

    handoff = root / ".agents/lead-handoff.md"

    if handoff.is_file():
        base = handoff.read_text(encoding="utf-8").split("## Base", 1)[-1].split("\n## ", 1)[0]

        if f"`{git('branch', '--show-current')}`" in base:
            return LEAD

    return None


def main():
    json.load(sys.stdin)
    text = role(Path(git("rev-parse", "--show-toplevel") or "."))

    if text:
        print(text)


if __name__ == "__main__":
    main()
