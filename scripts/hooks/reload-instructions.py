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


def current_branch() -> str:
    output = subprocess.run(["git", "branch", "--show-current"], capture_output=True, text=True)
    return output.stdout.strip()


def main() -> None:
    event = json.load(sys.stdin)
    root = repo_root()
    handoff = root / ".agents/lead-handoff.md"

    # Only the lead's own branch gets the handoff; workers start on other branches.
    if not handoff.is_file() or (root / ".target/worker/brief").is_file():
        return

    text = handoff.read_text(encoding="utf-8")

    if f"`{current_branch()}`" not in text.split("## Owner", 1)[0]:
        return

    # CLAUDE.md already loads AGENTS.md; point at the lead doc instead of injecting it.
    lead = (root / "docs/workflow/lead.md").read_text(encoding="utf-8")
    headings = [line.lstrip("# ") for line in lead.splitlines() if line.startswith("## ")]

    context = (
        f"Session {event.get('source', 'start')}: you are the lead. Resume from the handoff "
        "below; reread docs/workflow/lead.md sections as needed "
        "(`just section docs/workflow/lead.md <heading>`): " + ", ".join(headings) + ".\n\n" + text
    )

    output = {"hookEventName": "SessionStart", "additionalContext": context}
    print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
