#!/usr/bin/env python3
"""SessionStart hook (source "compact"): re-inject agent instructions.

After a context compaction the summary can drop rules. This prints AGENTS.md
and, when the session has auto-memory, its index plus every feedback memory,
so the next turn starts with the full instruction set again. Stdout of a
SessionStart hook is added to the model's context.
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
        "Context was compacted. Re-read and follow these instructions exactly:\n",
        section("AGENTS.md", root / "AGENTS.md"),
    ]

    memory = memory_dir(event.get("cwd", str(root)))
    index = memory / "MEMORY.md"

    if index.is_file():
        parts.append(section("Memory index", index))

        for note in sorted(memory.glob("*.md")):
            if note.name != "MEMORY.md" and "type: feedback" in note.read_text():
                parts.append(section(f"Memory {note.stem}", note))

    print("\n".join(parts))


if __name__ == "__main__":
    main()
