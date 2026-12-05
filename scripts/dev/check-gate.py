#!/usr/bin/env python3
"""Schedule the Rust lint, test and build stages of the check gate."""

from contextlib import ExitStack
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
from time import monotonic

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))
from bench_slot import physical_cores


def allowed_core_ids():
    """Reserve each physical core once, including when pinned to one sibling."""
    allowed = os.sched_getaffinity(0)
    topology = {cpu: min(siblings) for siblings in physical_cores() for cpu in siblings}

    return sorted({topology.get(cpu, cpu) for cpu in allowed})


def target_directory():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
    )
    return Path(json.loads(metadata)["target_directory"])


def reserve_gate(stack, cores):
    target = target_directory()
    target.mkdir(parents=True, exist_ok=True)
    uid = os.getuid()
    start = monotonic()

    # Older check recipes hold this file exclusively.
    legacy = stack.enter_context(open(f"/tmp/wm-check-{uid}.lock", "a"))
    fcntl.flock(legacy, fcntl.LOCK_SH)

    artifacts = stack.enter_context((target / ".stilra-check.lock").open("a"))
    fcntl.flock(artifacts, fcntl.LOCK_EX)

    for core in cores:
        handle = stack.enter_context(open(f"/tmp/wm-check-{uid}-cpu-{core}.lock", "a"))
        fcntl.flock(handle, fcntl.LOCK_EX)

    return monotonic() - start


def main():
    with ExitStack() as locks:
        waited = reserve_gate(locks, allowed_core_ids())
        print(f"check gate queue: {waited:.2f} s", file=sys.stderr, flush=True)

        return subprocess.call(["just", "check-locked"])


if __name__ == "__main__":
    sys.exit(main())
