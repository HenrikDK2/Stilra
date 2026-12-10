"""Squash-merge a worker branch, gate it, push and record it: one background call.

    scripts/dev/merge BRANCH [--tag TAG...] [--note TEXT] [--message-file F] [--skip STAGE]...
                            [--in-place]
    scripts/dev/merge --queue BRANCH... [--tag TAG...]   (FIFO, one at a time; see lead_queue.py)
    scripts/dev/merge --status

Fetches and squash-commits `origin/BRANCH` onto the lead branch tip in a scratch worktree
(`.target/lead/gate-wt`, detached, `.target` seeded from the lead's build cache), so the lead
tree stays clean and handoff commits can land during the gate. It runs `just gate --changed`
there, with this process as the lead gating PID (the Stop hook lets the turn end while it
lives). On success it lands the
squash in the lead tree (fast-forward; cherry-pick when only `.agents/` commits arrived meanwhile),
pushes and journals `TAG MERGED <sha> ...` (`.target/lead/journal.md`, state task -> merged; never
the tracked handoff). The commit message is
built from all worker commits (`lead_preflight.squash_message`: trailers dropped, merge commits
skipped; or `--message-file`). On a
conflict nothing changes; on a gate failure nothing is landed or pushed and the squash commit
stays in the worktree. `--in-place` gates the staged squash in the lead tree instead (it stays
staged on failure).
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
import shutil
import subprocess
import sys

import known_red
from lead_handoff import ROOT, git
import lead_journal
from lead_preflight import squash_message

SCRATCH = ".target/lead/gate-wt"
DEV_ENV_INPUTS = (
    r"(?m)^(flake\.nix|flake\.lock|nix/|scripts/dev/mold-linker|scripts/journey/minimize_client\.c)"
)


def run(work, *args):
    return subprocess.run(["git", *args], cwd=work, capture_output=True, text=True)


def wgit(work, *args):
    done = run(work, *args)

    if done.returncode:
        sys.exit(f"git {' '.join(args[:2])} failed: {(done.stderr or done.stdout).strip()[-300:]}")

    return done.stdout.strip()


def open_work(base, in_place):
    """The tree to squash and gate in: the lead tree, or the scratch worktree reset to `base`."""
    if in_place:
        return ROOT

    path = ROOT / SCRATCH
    git("worktree", "prune")

    if (path / ".git").exists():
        wgit(path, "checkout", "-q", "-f", "--detach", base)
        wgit(path, "clean", "-fdq")
    else:
        shutil.rmtree(path, ignore_errors=True)
        path.parent.mkdir(parents=True, exist_ok=True)
        git("worktree", "add", "-q", "--detach", str(path), base)
        seed_target(path)

    return path


def seed_target(path):
    """Seed the worktree's own `.target` (the sandbox requires it) with the lead build cache."""
    source = ROOT / ".target"
    (path / ".target").mkdir(exist_ok=True)

    for entry in source.iterdir() if source.is_dir() else []:
        if entry.name not in ("lead", "logs", "gate-cache"):
            subprocess.run(["cp", "-a", "--reflink=auto", str(entry), str(path / ".target")])


def squash(work, branch):
    """Stage the squash in `work`; return a conflict message or None."""
    done = run(work, "merge", "--squash", f"origin/{branch}")

    if done.returncode:
        files = wgit(work, "diff", "--name-only", "--diff-filter=U").split()
        wgit(work, "reset", "--hard", "HEAD")

        return f"conflict in {', '.join(files[:6]) or 'merge'}; tree restored"

    return None


def commit(work, text):
    done = subprocess.run(
        ["git", "commit", "-q", "-F", "-"], cwd=work, input=text, capture_output=True, text=True
    )

    if done.returncode:
        sys.exit(f"commit failed: {(done.stderr or done.stdout).strip()[-300:]}")

    return wgit(work, "rev-parse", "HEAD")


def land(sha, base, work=None, entries=()):
    """Bring the gated squash stack `base..sha` onto the lead branch."""
    if git("status", "--porcelain", "--untracked-files=no"):
        sys.exit(f"lead tree has tracked changes; gated squash kept as {sha[:9]} (cherry-pick it)")

    head = git("rev-parse", "HEAD")

    if head == base:
        git("merge", "--ff-only", "-q", sha)

        return

    moved = git("diff", "--name-only", base, head).split()
    other = [path for path in moved if not path.startswith(".agents/")]

    if other:
        touched = set(git("diff", "--name-only", base, sha).split())

        if work is None or touched & set(moved):
            sys.exit(
                f"lead branch moved beyond handoff commits ({other[0]}); re-run, gated {sha[:9]}"
            )

        land(rebased(work, base, head, sha, entries), head)

        return

    if run(ROOT, "cherry-pick", f"{base}..{sha}").returncode:
        run(ROOT, "cherry-pick", "--abort")
        sys.exit(f"cherry-pick of gated {sha[:9]} onto moved lead branch failed; aborted")


def rebased(work, base, head, sha, entries):
    """Main moved by commits that leave the squash's files alone: replay it, re-run lint only."""
    wgit(work, "checkout", "-q", "-f", "--detach", head)

    if run(work, "cherry-pick", f"{base}..{sha}").returncode:
        run(work, "cherry-pick", "--abort")
        sys.exit(f"rebase of gated {sha[:9]} onto moved lead branch failed; re-run")

    new = wgit(work, "rev-parse", "HEAD")
    code, output = gate(work, ["tests", "journey"])
    passes, report, _ = verdict(code, output, entries, work)

    if not passes:
        print("\n".join(report))
        sys.exit(f"lint failed on {sha[:9]} rebased onto {head[:9]}; nothing landed ({new[:9]})")

    print(f"main moved ({base[:9]}..{head[:9]}): rebased {sha[:9]} -> {new[:9]}, lint ok")

    return new


def gate(work, skips):
    """Run the changed-scope gate in `work`; return (exit code, output)."""
    gating = ROOT / ".target/lead/gating"
    gating.parent.mkdir(parents=True, exist_ok=True)
    gating.write_text(f"{os.getpid()}\n", encoding="utf-8")
    command = shlex.split(os.environ.get("STILRA_MERGE_GATE", ""))
    env = dict(os.environ)

    if work != ROOT:
        env.pop("CARGO_TARGET_DIR", None)  # the sandbox wants the worktree's own .target

    if not command:
        wrapper = "scripts/dev/dev"

        # The cached dev env is keyed on these inputs; use the worktree's own when they changed.
        if work != ROOT and not re.search(
            DEV_ENV_INPUTS, wgit(work, "diff", "--name-only", "HEAD~")
        ):
            wrapper = str(ROOT / wrapper)

        command = [wrapper, "just", "gate", "--changed"]

        for skip in skips:
            command += ["--skip", skip]

    try:
        done = subprocess.run(command, cwd=work, env=env, capture_output=True, text=True)
    finally:
        gating.unlink(missing_ok=True)

    return done.returncode, (done.stdout + done.stderr).strip()


def tail(text, count=30):
    return text.splitlines()[-count:]


def verdict(code, text, entries, work=ROOT, today=None):
    """Judge a gate run against the known-red list: (passes, report lines, handoff note)."""
    rows = known_red.stages(text)
    state, path = rows.get("journey", (None, None))
    header = text.splitlines()[0] if text else "gate: no output"
    failed = [stage for stage, (value, _) in rows.items() if value == "FAILED"]

    if code and failed != ["journey"]:
        return False, tail(text) or ["gate FAILED, no output"], ""

    if not code:
        stale = known_red.judge([], entries, today)[2] if state in ("ok", "cached") else []
        report = [header] + ([stale_line(stale)] if stale else [])
        flaky = flaky_note(text)

        return True, report + ([flaky] if flaky else []), flaky

    log = work / path if path and (work / path).exists() else None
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


def flaky_note(text):
    """`flaky (passed alone): a, b` when the gate recovered cases by re-running them alone."""
    found = re.search(r"(?m)^\s*flaky \(.*?passed alone\): journey (.*)$", text)

    return f"flaky (passed alone): {found[1]}" if found else ""


def stale_line(stale):
    return "STALE (passed; remove from known-red.toml): " + ", ".join(map(known_red.name, stale))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("branches", nargs="*", metavar="BRANCH")
    parser.add_argument("--queue", action="store_true", help="FIFO queue; one merge at a time")
    parser.add_argument("--status", action="store_true", help="one line per queue entry")
    parser.add_argument(
        "--tag", action="extend", nargs="+", default=[], help="one per branch, in order"
    )
    parser.add_argument("--note", default="")
    parser.add_argument("--message-file", help="commit message instead of the tip commit's")
    parser.add_argument("--skip", action="append", default=[], choices=["lint", "tests", "journey"])
    parser.add_argument(
        "--in-place", action="store_true", help="gate the staged squash in the lead tree"
    )
    args = parser.parse_args(argv)
    branches = [name.removeprefix("origin/") for name in args.branches]

    if args.status:
        import lead_queue

        return print("\n".join(lead_queue.status_lines()))

    if not branches:
        parser.error("BRANCH required (or --status)")

    if args.queue:
        import lead_queue

        if args.message_file and len(branches) > 1:
            sys.exit("several branches: no --message-file")

        message = Path(args.message_file).read_text(encoding="utf-8") if args.message_file else None

        return lead_queue.run(branches, args.tag, args.note, message, args.skip)

    if args.tag and len(args.tag) != len(branches):
        sys.exit(
            f"{len(branches)} branches, {len(args.tag)} tags: pass one --tag per branch, "
            "in order (`BRANCH_A BRANCH_B --tag TAG_A TAG_B`), or none"
        )

    if len(branches) > 1 and (args.in_place or args.message_file):
        sys.exit("several branches: no --in-place or --message-file")

    if git("status", "--porcelain", "--untracked-files=no"):
        sys.exit("tracked changes present; commit or stash first")

    entries = known_red.load()

    if gone := known_red.expired(entries):
        sys.exit(
            "known-red entries expired (fix, renew or remove): "
            + ", ".join(map(known_red.name, gone))
        )

    current = git("branch", "--show-current")

    for name in [*branches, current]:
        git("fetch", "--quiet", "origin", name)

    if git("rev-list", "--count", f"HEAD..origin/{current}") != "0":
        sys.exit(f"{current} is behind origin/{current}; pull first")

    texts = {}

    for branch in branches:
        if args.message_file:
            texts[branch] = Path(args.message_file).read_text(encoding="utf-8")
            continue

        texts[branch] = squash_message(branch, current)

    base = git("rev-parse", "HEAD")

    if not args.in_place:
        from lead_stack import stack

        tags = dict(zip(branches, args.tag))
        stack(branches, texts, base, args.skip, entries, tags, args.note)

        return

    branch = branches[0]
    text = texts[branch]

    if reason := squash(ROOT, branch):
        sys.exit(f"{branch}: {reason}")

    if not wgit(ROOT, "diff", "--cached", "--name-only"):
        sys.exit(f"{branch}: nothing to merge (already in {current})")

    # In place the gate sees the staged squash (a commit on the lead branch would diff main
    # against itself).
    code, output = gate(ROOT, args.skip)
    passes, report, red = verdict(code, output, entries)
    print("\n".join(report))

    if not passes:
        sys.exit(
            f"{branch}: gate FAILED; nothing committed or pushed; squash staged in the lead tree"
        )

    commit(ROOT, text)
    sha = git("rev-parse", "--short", "HEAD")
    tag = (args.tag or [branch.split("/")[-1]])[0]
    subject = text.splitlines()[0][:70]
    note = "; ".join(part for part in (args.note, red) if part)
    note = f"; {note}" if note else ""
    lead_journal.merged(ROOT, tag, f"{tag} MERGED {sha} ({subject}); gate ok{note}")
    git("push", "-q", "origin", "HEAD")
    print(f"merged {sha}, journaled, pushed {current}")


if __name__ == "__main__":
    main()
