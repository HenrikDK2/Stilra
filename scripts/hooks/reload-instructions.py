#!/usr/bin/env python3
"""SessionStart hook (source "compact"): point the session back at its rules.

Claude Code already re-attaches CLAUDE.md (and through it AGENTS.md) and the
auto-memory index after a compaction, so this prints only what they lack: a
reminder to follow them and, when the session has auto-memory, its lead-state
notes (current merges, agent IDs, queue). Other memory files are read on
demand from the index. Stdout of a SessionStart hook is added to the model's
context.
"""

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


def section(title: str, path: pathlib.Path) -> str:
    return f"===== {title} ({path}) =====\n{path.read_text()}\n"


def main() -> None:
    event = json.load(sys.stdin)
    root = repo_root()
    parts = [
        "Context was compacted. Follow AGENTS.md and the memory index already in "
        "context exactly; Read a memory file before acting on its index line.\n",
    ]

    memory = memory_dir(event.get("cwd", str(root)))

    for note in sorted(memory.glob("lead-state*.md")):
        parts.append(section(f"Memory {note.stem}", note))

    print("\n".join(parts))


if __name__ == "__main__":
    main()
