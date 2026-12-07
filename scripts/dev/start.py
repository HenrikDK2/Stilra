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


def main():
    root = git("rev-parse", "--show-toplevel")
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
