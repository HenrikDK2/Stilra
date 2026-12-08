#!/usr/bin/env python3
"""Restore current repository instructions to the compacted session."""

import json
import pathlib
import subprocess
import sys


def repo_root() -> pathlib.Path:
    output = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        capture_output=True,
        text=True,
        check=True,
    )
    return pathlib.Path(output.stdout.strip())


def main() -> None:
    event = json.load(sys.stdin)

    if event.get("source") != "compact":
        return

    # CLAUDE.md already reloads AGENTS.md after compaction, so only point at
    # the lead doc and list its sections instead of injecting both files.
    lead = (repo_root() / "docs/workflow/lead.md").read_text(encoding="utf-8")
    headings = [line.lstrip("# ") for line in lead.splitlines() if line.startswith("## ")]

    context = (
        "Resumed after compaction. AGENTS.md is current via CLAUDE.md. "
        "The lead rereads docs/workflow/lead.md before the next dispatch, review or merge "
        "(`just section docs/workflow/lead.md <heading>`): " + ", ".join(headings) + "."
    )

    output = {"hookEventName": "SessionStart", "additionalContext": context}
    print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
