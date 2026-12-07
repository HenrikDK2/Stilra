"""Record lead closeout findings for the exact sessions in a handoff."""

import json
from pathlib import Path

from agent_cleanup_state import MAIN, git, idle, paseo, related, require, worktrees


def record_reviews(record, sha, evidence):
    root = Path(git("rev-parse", "--show-toplevel")).resolve()
    require(
        root == next(iter(worktrees())) and git("symbolic-ref", "HEAD") == MAIN,
        "record session reviews from the lead checkout on main",
    )
    require(
        record["sha"] == sha and not record["done"] and not record["archiving"],
        "review must match the current handoff",
    )
    rows = related(paseo("ls", "--global", "--all"), Path(record["path"]), record["workspace"])
    notes = json.loads(Path(evidence).read_text())
    require(
        isinstance(notes, dict)
        and record["agent"] in notes
        and notes.keys() == {row["id"] for row in rows},
        "provide findings keyed by each assignment agent ID, including archived predecessors",
    )
    reviews = {}

    for row in rows:
        note = notes[row["id"]]
        require(row["archivedAt"] or idle(row), "session still active")
        require(
            isinstance(note, dict)
            and type(note.get("turn")) is int
            and all(
                isinstance(note.get(key), str) and note[key].strip()
                for key in ("finding", "action")
            ),
            "session review needs an integer transcript entry, finding and action",
        )
        timeline = paseo("logs", row["id"])
        outstanding = note.get("outstanding")
        require(
            isinstance(outstanding, list)
            and all(isinstance(item, str) and item.strip() for item in outstanding),
            "list outstanding work or reviews; use [] after all are resolved",
        )
        require(
            timeline.get("agentId") == row["id"] and 1 <= note["turn"] <= len(timeline["items"]),
            "review entry outside this session's transcript",
        )
        reviews[row["id"]] = {**note, "activity": row["updatedAt"]}

    record["sessionReviews"] = reviews
