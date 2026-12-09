"""Squash-merge a worker branch, gate it, push and record it: one background call.

    scripts/dev/merge BRANCH [--tag TAG] [--note TEXT] [--message-file F] [--skip STAGE]...

Fetches, squash-merges `origin/BRANCH` into the index of the current (lead) branch and runs
`just gate --changed` on that staged squash (after a commit the gate would diff main against
itself), with this process as the lead gating PID (the Stop hook lets the turn end while it
lives). On success it commits with the worker's tip commit message (or `--message-file`;
attribution trailers dropped), pushes and appends `TAG MERGED <sha> ...` to the handoff
Workers section. On a conflict the tree is restored; on a gate failure nothing is committed or
pushed and the staged squash stays in the tree for the lead to fix and commit or reset.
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
    parser.add_argument("--message-file", help="commit message instead of the tip commit's")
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

    if args.message_file:
        text = Path(args.message_file).read_text(encoding="utf-8")
    else:
        text = message(branch)
        commits = git("rev-list", "--count", f"origin/{current}..origin/{branch}")

        if commits != "1":
            print(
                f"note: {commits} worker commits, message = tip only (--message-file to override)"
            )

    # Gate the staged squash: after the commit `gate --changed` would diff main against itself.
    code, tail = gate(args.skip)
    print(tail)

    if code:
        sys.exit(f"{branch}: gate FAILED on the staged squash; nothing committed or pushed")

    commit = subprocess.run(
        ["git", "commit", "-q", "-F", "-"], cwd=ROOT, input=text, capture_output=True, text=True
    )

    if commit.returncode:
        sys.exit(f"commit failed: {(commit.stderr or commit.stdout).strip()[-300:]}")

    sha = git("rev-parse", "--short", "HEAD")

    tag = args.tag or branch.split("/")[-1]
    subject = text.splitlines()[0][:70]
    note = f"; {args.note}" if args.note else ""
    handoff = record("Workers", f"{tag} MERGED {sha} ({subject}); gate ok{note}", push=False)
    git("push", "-q", "origin", "HEAD")
    print(f"merged {sha}, handoff {handoff}, pushed {current}")


if __name__ == "__main__":
    main()
