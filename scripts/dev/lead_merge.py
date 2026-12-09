"""Squash-merge a worker branch, gate it, push and record it: one background call.

    scripts/dev/merge BRANCH [--tag TAG] [--note TEXT] [--message-file F] [--skip STAGE]...

Fetches, squash-merges `origin/BRANCH` into the index of the current (lead) branch and runs
`just gate --changed` on that staged squash (after a commit the gate would diff main against
itself), with this process as the lead gating PID (the Stop hook lets the turn end while it
lives). On success it commits with the worker's tip commit message (or `--message-file`;
attribution trailers dropped), pushes and appends `TAG MERGED <sha> ...` to the handoff
Workers section. On a conflict the tree is restored; on a gate failure nothing is committed or
pushed and the staged squash stays in the tree for the lead to fix and commit or reset.
Journey failures all listed in `known-red.toml` (unexpired) do not block; unlisted ones block
(journey, renderer, assertion, log path), passed entries are reported stale, expired ones block
before the gate runs.
Run it with run_in_background: true and read the one summary it prints.
"""

import argparse
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

import known_red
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

    return done.returncode, (done.stdout + done.stderr).strip()


def tail(text, count=30):
    return text.splitlines()[-count:]


def verdict(code, text, entries, today=None):
    """Judge a gate run against the known-red list: (passes, report lines, handoff note)."""
    rows = known_red.stages(text)
    state, path = rows.get("journey", (None, None))
    header = text.splitlines()[0] if text else "gate: no output"
    failed = [stage for stage, (value, _) in rows.items() if value == "FAILED"]

    if code and failed != ["journey"]:
        return False, tail(text), ""

    if not code:
        stale = known_red.judge([], entries, today)[2] if state in ("ok", "cached") else []
        report = [header] + ([stale_line(stale)] if stale else [])

        return True, report, ""

    log = ROOT / path if path and (ROOT / path).exists() else None
    found = known_red.failures(log.read_text(errors="replace") if log else text)

    if not found:
        return False, [header, "journey FAILED, no failure lines parsed", *tail(text, 20)], ""

    unlisted, listed, stale = known_red.judge(found, entries, today)
    report = [header]
    report += [
        f"UNLISTED {i['case']} {i['renderer']}: {i['cause']} | {i['log']}" for i in unlisted[:20]
    ]
    names = ", ".join(sorted(f"{i['case']}/{known_red.short(i['renderer'])}" for i in listed))
    report += [f"known-red failed ({len(listed)}): {names}"] if listed else []
    report += [stale_line(stale)] if stale else []

    return not unlisted, report[:30], f"known-red: {names}" if listed else ""


def stale_line(stale):
    return "STALE (passed; remove from known-red.toml): " + ", ".join(map(known_red.name, stale))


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

    entries = known_red.load()

    if gone := known_red.expired(entries):
        sys.exit(
            "known-red entries expired (fix, renew or remove): "
            + ", ".join(map(known_red.name, gone))
        )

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
    code, output = gate(args.skip)
    passes, report, red = verdict(code, output, entries)
    print("\n".join(report))

    if not passes:
        sys.exit(f"{branch}: gate FAILED on the staged squash; nothing committed or pushed")

    args.note = "; ".join(part for part in (args.note, red) if part)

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
