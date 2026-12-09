"""Squash-merge a worker branch, gate it, push and record it: one background call.

    scripts/dev/merge BRANCH [--tag TAG] [--note TEXT] [--skip lint|tests|journey]...

Fetches, squash-merges `origin/BRANCH` onto the current (lead) branch with the worker's tip
commit message (report body kept, attribution trailers dropped), runs
`just gate --changed` with this process as the lead gating PID (the Stop hook lets the turn
end while it lives), then on success pushes and appends `TAG MERGED <sha> ...` to the
handoff Workers section in a second pushed commit. On a conflict the tree is restored; on a
gate failure nothing is pushed and the merge commit stays local for the lead to fix or drop.
Run it with run_in_background: true and read the one summary it prints.
"""

import argparse
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

from lead_handoff import ROOT, git, record

TRAILER = re.compile(r"(?im)^(?:co-authored-by|claude-session|generated with)\b.*\n?")


def message(branch):
    """The worker report (tip commit message) without attribution trailers."""
    return TRAILER.sub("", git("log", "-1", "--format=%B", f"origin/{branch}")).strip() + "\n"


def squash(branch):
    """Stage the squash; return a conflict message or None."""
    done = subprocess.run(
        ["git", "merge", "--squash", f"origin/{branch}"], cwd=ROOT, capture_output=True, text=True
    )

    if done.returncode:
        files = git("diff", "--name-only", "--diff-filter=U").split()
        git("reset", "--hard", "HEAD")

        return f"conflict in {', '.join(files[:6]) or 'merge'}; tree restored"

    return None


def gate(skips):
    """Run the changed-scope gate; return (exit code, output tail)."""
    gating = ROOT / ".target/lead/gating"
    gating.parent.mkdir(parents=True, exist_ok=True)
    gating.write_text(f"{os.getpid()}\n", encoding="utf-8")
    command = shlex.split(os.environ.get("STILRA_MERGE_GATE", ""))

    if not command:
        command = ["scripts/dev/dev", "just", "gate", "--changed"]

        for skip in skips:
            command += ["--skip", skip]

    try:
        done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    finally:
        gating.unlink(missing_ok=True)

    lines = (done.stdout + done.stderr).strip().splitlines()

    return done.returncode, "\n".join(lines[-40:])


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("branch")
    parser.add_argument("--tag")
    parser.add_argument("--note", default="")
    parser.add_argument("--skip", action="append", default=[], choices=["lint", "tests", "journey"])
    args = parser.parse_args(argv)
    branch = args.branch.removeprefix("origin/")

    if git("status", "--porcelain", "--untracked-files=no"):
        sys.exit("tracked changes present; commit or stash first")

    git("fetch", "--quiet", "origin", branch)
    current = git("branch", "--show-current")
    git("fetch", "--quiet", "origin", current)

    if git("rev-list", "--count", f"HEAD..origin/{current}") != "0":
        sys.exit(f"{current} is behind origin/{current}; pull first")

    if reason := squash(branch):
        sys.exit(f"{branch}: {reason}")

    if not git("diff", "--cached", "--name-only"):
        sys.exit(f"{branch}: nothing to merge (already in {current})")

    text = message(branch)
    commit = subprocess.run(
        ["git", "commit", "-q", "-F", "-"], cwd=ROOT, input=text, capture_output=True, text=True
    )

    if commit.returncode:
        sys.exit(f"commit failed: {(commit.stderr or commit.stdout).strip()[-300:]}")

    sha = git("rev-parse", "--short", "HEAD")
    code, tail = gate(args.skip)
    print(tail)

    if code:
        sys.exit(f"merge {sha} of {branch}: gate FAILED; not pushed (local commit, fix or reset)")

    tag = args.tag or branch.split("/")[-1]
    subject = text.splitlines()[0][:70]
    note = f"; {args.note}" if args.note else ""
    handoff = record("Workers", f"{tag} MERGED {sha} ({subject}); gate ok{note}", push=False)
    git("push", "-q", "origin", "HEAD")
    print(f"merged {sha}, handoff {handoff}, pushed {current}")


if __name__ == "__main__":
    main()
