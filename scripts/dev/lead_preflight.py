"""Pre-flight for a worker branch before the gate, and the squash message built from its commits.

`problems()` finds in seconds what would otherwise fail a merge minutes in: a conflict with the
lead branch, a path with no `journey-paths.toml` entry, a measurement without Perf-doc.
`squash_message()` joins all worker commits: attribution trailers stripped, merge commits skipped.
"""

from importlib.machinery import SourceFileLoader
from pathlib import Path
import re
import subprocess

from lead_handoff import ROOT, git

TRAILER = re.compile(
    r"(?im)^(?:co-authored-by|claude-session|generated with)\b.*\n?|^https://claude\.ai/code/\S*\n?"
)
UNMAPPED = "has no entry in"
PERF = "docs/performance/performance.md"


def squash_message(branch, current):
    """Newest non-merge commit message, older commit subjects, and any Perf-doc trailers."""
    log = git("log", "--no-merges", "--format=%B%x01", f"origin/{current}..origin/{branch}")
    commits = [TRAILER.sub("", raw).strip() for raw in log.split("\x01") if raw.strip()]

    if not commits:
        return TRAILER.sub("", git("log", "-1", "--format=%B", f"origin/{branch}")).strip() + "\n"

    text = commits[0]
    older = [c.splitlines()[0] for c in commits[1:] if c.strip()]
    text += "\n\nCommits:\n" + "\n".join(f"- {subject}" for subject in older) if older else ""
    kept = set(re.findall(r"(?m)^Perf-doc:.*$", text))
    extra = [t for c in commits[1:] for t in re.findall(r"(?m)^Perf-doc:.*$", c) if t not in kept]

    return text + ("\n\n" + "\n".join(dict.fromkeys(extra)) if extra else "") + "\n"


def conflicts(branch, current):
    """Files that conflict when `branch` merges into `current`, or [] (merge-tree, no checkout)."""
    refs = [f"origin/{current}", f"origin/{branch}"]
    done = subprocess.run(
        ["git", "merge-tree", "--write-tree", "--name-only", *refs],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )

    if done.returncode != 1:
        return []

    names = done.stdout.split("\n\n", 1)[0].splitlines()[1:]

    return names or ["(unknown file)"]


def unmapped(work):
    """The `journey_paths.py` reason when a path of the staged squash in `work` is unmapped."""
    script = Path(work) / "scripts/journey/journey_paths.py"
    paths = subprocess.run(
        ["git", "diff", "--cached", "--name-only"], cwd=work, capture_output=True, text=True
    ).stdout.split()

    if not script.is_file() or not paths:
        return ""

    done = subprocess.run(
        ["python3", str(script), *paths], cwd=work, capture_output=True, text=True
    )

    return next((x for x in done.stderr.splitlines() if UNMAPPED in x), "")


def perf_missing(text, touched):
    """The measured-change rule of `check-perf-doc.py` applied to the squash message."""
    module = SourceFileLoader("perf", str(ROOT / "scripts/checks/check-perf-doc.py"))

    try:
        perf = module.load_module()
    except (OSError, ImportError):
        return False

    return bool(
        perf.MEASUREMENT.search(text) and not perf.EXEMPTION.search(text) and PERF not in touched
    )


def problems(branch, current, text, work):
    """Pre-flight findings for `branch` (one line each); `work` is a scratch tree at `current`."""
    if found := conflicts(branch, current):
        return [f"conflicts with {current}: {', '.join(found[:6])}"]

    run = lambda *a: subprocess.run(["git", *a], cwd=work, capture_output=True, text=True)  # noqa
    staged = run("merge", "--squash", f"origin/{branch}")
    out = []

    try:
        if staged.returncode:
            return [f"squash failed: {staged.stderr.strip()[-200:]}"]

        touched = run("diff", "--cached", "--name-only").stdout.split()

        if not touched:
            return ["nothing to merge (already in the lead branch)"]

        if reason := unmapped(work):
            out.append(f"journey path map: {reason}")

        if perf_missing(text, touched):
            out.append("measured change without Perf-doc trailer or performance.md update")
    finally:
        run("reset", "--hard", "HEAD")

    return out
