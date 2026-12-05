#!/usr/bin/env python3
"""After compaction, remind Claude of existing rules and reload lead-state notes."""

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


def memory_dir(cwd: str) -> pathlib.Path:
    # Claude Code keys project memory by the cwd with "/" replaced by "-".
    key = cwd.replace("/", "-")
    return pathlib.Path.home() / ".claude" / "projects" / key / "memory"


def main() -> None:
    event = json.load(sys.stdin)
    root = repo_root()
    memory = memory_dir(event.get("cwd", str(root)))
    print("Follow AGENTS.md and the memory index. Read indexed files before acting on them.")

    for note in sorted(memory.glob("lead-state*.md")):
        print(f"\n{note}:")
        print(note.read_text())


if __name__ == "__main__":
    main()
