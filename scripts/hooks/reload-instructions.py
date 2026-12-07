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

    root = repo_root()
    sections = ["Resume under these current instructions. docs/lead.md applies to the lead."]

    for name in ("AGENTS.md", "docs/lead.md"):
        sections.append(f"{name}\n{(root / name).read_text(encoding='utf-8')}")

    output = {"hookEventName": "SessionStart", "additionalContext": "\n\n".join(sections)}
    print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
