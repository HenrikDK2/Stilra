#!/usr/bin/env python3
"""Keep the lead handoff current so a cleared lead can resume from it.

Active only on the branch named in `.agents/lead-handoff.md` (`## Base`) and never
for a briefed worker. Ending the turn is refused while the handoff has uncommitted
edits, commits landed after the last handoff update, or the branch is unpushed. A live PID in
`.target/lead/gating` (`echo $$ > .target/lead/gating; just gate`) lets the turn end while
gates run, so a merge is pushed only after they pass; its exit wakes the lead.
"""

import json
from pathlib import Path
import re
import subprocess
import sys

HANDOFF = ".agents/lead-handoff.md"


def git(*args):
    result = subprocess.run(["git", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def lead_branch(text):
    """Return the first backticked branch in the `## Base` section."""
    base = text.split("## Base", 1)[-1].split("\n## ", 1)[0]
    found = re.search(r"`([^`\s]+)`", base)

    return found.group(1) if found else None


def gating(root):
    """True while the PID in `.target/lead/gating` lives: gates run, push only after they pass."""
    try:
        pid = int((root / ".target/lead/gating").read_text().split()[0])
        Path(f"/proc/{pid}").stat()
    except (OSError, ValueError, IndexError):
        return False

    return True


def merging():
    """True while a merge script (`lead_merge.py`, `scripts/dev/merge`) runs.

    It commits locally and pushes only after its gates pass, so unpushed commits and a
    stale handoff are states the lead cannot change meanwhile; its exit wakes the lead.
    """
    for entry in Path("/proc").glob("[0-9]*/cmdline"):
        try:
            words = entry.read_bytes().split(b"\0")
        except OSError:
            continue

        if any(w.endswith((b"lead_merge.py", b"dev/merge")) for w in words[:4]):
            return True

    return False


def refusal():
    """Return why the lead may not stop yet, or None."""
    root = Path(git("rev-parse", "--show-toplevel") or ".")
    handoff = root / HANDOFF

    if not handoff.is_file() or (root / ".target/worker/brief").is_file():
        return None

    if git("branch", "--show-current") != lead_branch(handoff.read_text(encoding="utf-8")):
        return None

    if gating(root) or merging():
        return None

    if git("status", "--porcelain", "--", f":/{HANDOFF}"):
        return f"Commit and push the edited {HANDOFF}."

    last = git("log", "-1", "--format=%H", "--", f":/{HANDOFF}")
    later = git("rev-list", "--count", f"{last}..HEAD") if last else "1"

    # Commits that only touch .agents/ (plans, handoff itself) carry no state to record.
    outside = (
        git("diff", "--name-only", last, "HEAD", "--", ":/", ":(top,exclude).agents")
        if last
        else "x"
    )

    if later != "0" and not outside:
        later = "0"

    if later != "0":
        return (
            f"{later} commit(s) landed after the last {HANDOFF} update. Update Base, "
            "Workers, Queued, Known failures and Next actions, then commit and push it."
        )

    # Only commits missing upstream can be pushed; behind or no upstream is not the lead's to fix.
    if git("rev-list", "--count", "@{upstream}..HEAD") not in ("", "0"):
        return f"Unpushed commits: `git push origin HEAD` so {HANDOFF} survives this session."

    return None


def main():
    json.load(sys.stdin)

    if reason := refusal():
        print(json.dumps({"decision": "block", "reason": reason}))


if __name__ == "__main__":
    main()
