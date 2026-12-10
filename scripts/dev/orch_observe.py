"""Observe worker branches without inference: tip, age, status trailers, conflict, merge queue.

Worker status protocol: the tip commit of a worker branch carries trailers (last paragraph of the
body), machine-read by `orchestrate` and `orchestrate wait`:

    Worker-Status: working | done | blocked | waiting
    Worker-Gates: lint=0 verdict=0        (gate=exit code or pass/fail; else fails; no `=`: prose)
    Worker-Ask: <one-line question for the lead>   (blocked/waiting)

Branches without trailers fall back to the `watch.py` body markers (`blocked:` line; `done` or a
`gates` line), so older workers keep working.
"""

import json
import re
import subprocess

TRAILER = re.compile(r"(?im)^Worker-(Status|Gates|Ask):[ \t]*(.*?)[ \t]*$")
PASS = {"0", "pass", "ok", "passed", "green", "clean"}
FULL = re.compile(r"(\d+)/\1")  # `stress=20/20`: a count that all passed
STATES = {"working", "done", "blocked", "waiting"}
LEGACY_DONE = re.compile(r"(?im)^(?:done\b|gates?\b)")
LEGACY_BLOCKED = re.compile(r"(?im)^blocked:[ \t]*(.*)$")


def git(root, *args):
    done = subprocess.run(["git", "--no-pager", *args], cwd=root, capture_output=True, text=True)

    return done.stdout.strip() if done.returncode == 0 else ""


def parse_status(body):
    """{status, gates, gates_ok, ask} from a commit body; status None when nothing is declared."""
    found = {k.lower(): v for k, v in TRAILER.findall(body)}
    gates = {}

    for item in re.split(r"[\s,;]+", found.get("gates", "")):
        name, sep, value = item.partition("=")

        # Prose ("lint ok; journey files 3/3") declares no gate: never report it as a failure.
        if name and sep:
            gates[name] = value or "?"

    status = found.get("status", "").lower() or None

    if status not in STATES:
        blocked = LEGACY_BLOCKED.search(body)

        if blocked:
            status, found["ask"] = "blocked", found.get("ask") or blocked.group(1)
        else:
            status = "done" if LEGACY_DONE.search(body) else None

    failed = sorted(
        k for k, v in gates.items() if v.lower() not in PASS and not FULL.fullmatch(v)
    )

    return {"status": status, "gates": gates, "failed": failed, "ask": found.get("ask", "")}


def fetch(root, branches, main="main"):
    """One fetch of main and the named branches that exist on origin (missing ones skipped)."""
    names = git(root, "ls-remote", "--heads", "origin").split()
    present = {n.removeprefix("refs/heads/") for n in names if n.startswith("refs/heads/")}
    wanted = [b for b in sorted(set(branches)) if b in present]
    git(root, "fetch", "--quiet", "--prune", "origin", main, *wanted)

    return set(wanted)


def conflicts(root, ref, main="origin/main"):
    done = subprocess.run(
        ["git", "merge-tree", "--write-tree", main, ref], cwd=root, capture_output=True, text=True
    )

    return done.returncode == 1


def observe(root, branch, main="origin/main"):
    """Observation of `origin/branch`, or None when the branch does not exist."""
    ref = f"origin/{branch}"
    record = git(root, "log", "-1", "--format=%H%x00%ct%x00%B", ref)

    if not record:
        return None

    sha, stamp, body = record.split("\x00", 2)
    ahead = git(root, "rev-list", "--count", f"{main}..{ref}")
    seen = {"sha": sha, "time": int(stamp), "ahead": int(ahead or 0), **parse_status(body)}
    seen["conflict"] = seen["status"] == "done" and conflicts(root, ref, main)

    return seen


def queue_entries(root):
    """Merge queue entries (`lead_queue.py`) by branch; the newest entry per branch wins."""
    try:
        entries = json.loads((root / ".target/lead/queue.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}

    return {e["branch"]: e for e in entries}
