#!/usr/bin/env python3
"""Print the orientation an agent needs at session start, in one short block.

Replaces separate calls for git status, git log, the main tip, the worktree list,
CPU affinity, nix and render nodes.
"""

import os
from pathlib import Path
import shutil
import subprocess


def git(*args):
    result = subprocess.run(["git", "--no-pager", *args], capture_output=True, text=True)

    return result.stdout.strip() if result.returncode == 0 else ""


def cpu_ranges(cpus):
    """Format CPU numbers as ranges, for example 1-7,9-15."""
    ranges = []

    for cpu in sorted(cpus):
        if ranges and ranges[-1][1] == cpu - 1:
            ranges[-1][1] = cpu
        else:
            ranges.append([cpu, cpu])

    return ",".join(str(low) if low == high else f"{low}-{high}" for low, high in ranges)


def divergence():
    counts = git("rev-list", "--left-right", "--count", "main...HEAD").split()

    if len(counts) != 2:
        return "main unknown"

    behind, ahead = counts

    return f"{ahead} ahead of main, {behind} behind"


def sync_main():
    """Fast-forward local `main` to origin in a fresh clone, which has no `origin/main` ref.

    Never moves `main` backwards or off unpushed commits, and leaves a checked-out `main` alone.
    """
    if git("branch", "--show-current") == "main":
        return None

    # A shallow cloud clone stays shallow: full history would cost a long download.
    depth = ["--depth", "100"] if git("rev-parse", "--is-shallow-repository") == "true" else []
    fetched = subprocess.run(["git", "fetch", "-q", *depth, "origin", "main"], capture_output=True)

    if fetched.returncode:
        return "main fetch failed (offline?); main may be stale"

    local = git("rev-parse", "--verify", "-q", "main")
    tip = git("rev-parse", "FETCH_HEAD")

    if local == tip:
        return None

    behind = ["git", "merge-base", "--is-ancestor", "main", "FETCH_HEAD"]

    if local and subprocess.run(behind, capture_output=True).returncode:
        return "main has commits origin lacks; not moved"

    git("branch", "-f", "main", "FETCH_HEAD")

    if git("rev-parse", "main") == tip:
        return f"main set to origin {tip[:9]}"

    return "main not moved (checked out elsewhere?)"


def install_commit_msg(root):
    """Install the repository commit-msg hook (strips attribution lines) when missing or stale."""
    source = Path(root) / "scripts/hooks/commit-msg"
    target = Path(git("rev-parse", "--git-common-dir") or ".git").resolve() / "hooks/commit-msg"

    if not source.is_file() or (target.is_file() and target.read_bytes() == source.read_bytes()):
        return None

    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    target.chmod(0o755)

    return "commit-msg hook installed"


def main():
    root = git("rev-parse", "--show-toplevel")

    for note in (sync_main(), install_commit_msg(root)):
        if note:
            print(note)

    branch = git("branch", "--show-current") or "detached"
    dirty = [line for line in git("status", "--short").splitlines() if line]
    worktrees = git("worktree", "list", "--porcelain").count("worktree ")
    render_nodes = sorted(path.name for path in Path("/dev/dri").glob("renderD*"))

    print(f"worktree {root} on {branch}, {divergence()}")
    print(f"HEAD {git('log', '-1', '--format=%h %s')}")
    print(f"main {git('log', '-1', '--format=%h %s', 'main')}")
    names = " ".join(line[3:] for line in dirty[:8])
    nodes = " ".join(render_nodes) or "none"
    nix = "yes" if shutil.which("nix") else "no"

    print(f"dirty {len(dirty)}" + (f": {names}" if dirty else ""))
    print(f"worktrees {worktrees}")

    fields = "--format=%(refname:strip=2) %(objectname:short)"
    pending = git("for-each-ref", fields, "refs/handoffs/")

    for handoff in pending.splitlines():
        print(f"pending handoff {handoff}")

    print(f"cpus {cpu_ranges(os.sched_getaffinity(0))}")
    print(f"nix {nix}, render nodes {nodes}")


if __name__ == "__main__":
    main()
