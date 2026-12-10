#!/usr/bin/env python3
"""Restore current repository instructions to the compacted session."""

import json
import pathlib
import re
import subprocess
import sys

# Claude Code's hook context cap is 10,000 characters; keep slack for the JSON wrapper.
LIMIT = 9800
# Untracked event journal (`scripts/dev/lead-event`): newest lines shown after the handoff.
JOURNAL = ".target/lead/journal.md"
JOURNAL_BYTES = 1500
# Sections dropped last when the handoff exceeds the cap, most important at the end.
DROP_LAST = ["Workers", "Decisions", "Owner requests (open)", "Next actions", "Base"]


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


def fit(text: str, budget: int) -> str:
    """Return whole handoff sections that fit budget, naming any left out.

    Claude Code caps hook context at 10,000 characters and otherwise shows only a
    2,000-character preview, so an oversized handoff must never be passed through whole.
    """
    if len(text) <= budget:
        return text

    sections = re.split(r"(?m)^(?=## )", text)
    title = [part.splitlines()[0].lstrip("# ") if part.strip() else "" for part in sections]
    # Least needed to resume first; anything unlisted goes before these.
    order = [*(t for t in title if t not in DROP_LAST), *(t for t in DROP_LAST if t in title)]
    omitted = []

    def size():
        return sum(len(part) for part, name in zip(sections, title) if name not in omitted)

    # Reserve room for the closing note that names the omitted sections.
    while size() > budget - 300:
        dropped = next((name for name in order if name and name not in omitted), None)

        if dropped is None:
            break

        omitted.append(dropped)

    kept = "".join(part for part, name in zip(sections, title) if name not in omitted)

    return (
        kept.rstrip() + "\n\nOmitted, over the 10,000-character hook cap (read "
        f"`.agents/lead-handoff.md`): {', '.join(omitted)}\n"
    )[:budget]


def journal_tail(root: pathlib.Path) -> str:
    """Newest whole journal lines within JOURNAL_BYTES, as a titled block ("" when empty)."""
    path = root / JOURNAL

    if not path.is_file():
        return ""

    kept, size = [], 0

    for line in reversed(path.read_text(encoding="utf-8", errors="replace").splitlines()):
        size += len(line.encode("utf-8")) + 1

        if size > JOURNAL_BYTES:
            break

        kept.append(line)

    if not kept:
        return ""

    return "\n## Journal (untracked, newest last)\n" + "\n".join(reversed(kept)) + "\n"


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

    header = (
        f"Session {event.get('source', 'start')}: you are the lead. Resume from the handoff "
        "below; reread docs/workflow/lead.md sections as needed "
        "(`just section docs/workflow/lead.md <heading>`): " + ", ".join(headings) + ".\n\n"
    )
    journal = journal_tail(root)
    context = header + fit(text, LIMIT - len(header) - len(journal)) + journal

    output = {"hookEventName": "SessionStart", "additionalContext": context}
    print(json.dumps({"hookSpecificOutput": output}))


if __name__ == "__main__":
    main()
