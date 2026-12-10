"""Untracked lead event journal: `.target/lead/journal.md`, append-only, never committed.

Every dispatch, owner request and worker state change is one timestamped line here; the tracked
handoff changes only at milestones (`lead-event --commit`). The SessionStart hook shows the tail.
"""

import os
from pathlib import Path
import time

PATH = ".target/lead/journal.md"
LINE_BYTES = 600
ROTATE_BYTES = 200_000


def append(root, text, now=None):
    """Append `text` as one timestamped line (whitespace collapsed); return the line written."""
    path = Path(root) / PATH
    path.parent.mkdir(parents=True, exist_ok=True)
    stamp = time.strftime("%m-%d %H:%M", time.localtime(now))
    line = f"- {stamp} {' '.join(text.split())}"
    line = line.encode("utf-8")[:LINE_BYTES].decode("utf-8", "ignore")

    if path.exists() and path.stat().st_size > ROTATE_BYTES:
        os.replace(path, path.with_suffix(".old.md"))

    # One O_APPEND write: concurrent appenders cannot interleave inside a line.
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o644)

    try:
        os.write(fd, (line + "\n").encode("utf-8"))
    finally:
        os.close(fd)

    return line


def merged(root, tag, line):
    """Record a landed merge: journal line plus `status=merged` for a matching state task.

    Merges never touch the tracked handoff (it is capped; growth there failed the next gate)."""
    append(root, line)

    from orch_state import Store

    with Store(root) as store:
        if tag in store.tasks:
            store.set_task(tag, by="merge", status="merged")


def tail(root, limit=1500):
    """Newest whole lines of the journal that fit in `limit` bytes ("" when none)."""
    path = Path(root) / PATH

    if not path.is_file():
        return ""

    kept, size = [], 0

    for line in reversed(path.read_text(encoding="utf-8", errors="replace").splitlines()):
        size += len(line.encode("utf-8")) + 1

        if size > limit:
            break

        kept.append(line)

    return "\n".join(reversed(kept))
