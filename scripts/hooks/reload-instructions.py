#!/usr/bin/env python3
"""After compaction, remind Claude of existing rules and reload docs/lead.md."""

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
    json.load(sys.stdin)
    lead = repo_root() / "docs" / "lead.md"
    print("Follow AGENTS.md and docs/lead.md. Durable facts go in repo docs, never private memory.")

    if lead.exists():
        print(f"\n{lead}:")
        print(lead.read_text())


if __name__ == "__main__":
    main()
