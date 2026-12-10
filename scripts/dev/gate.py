#!/usr/bin/env python3
"""Single gate: lint, affected tests and journeys in parallel slots, one summary.

    scripts/dev/gate.py [--changed] [--no-cache] [--skip STAGE]...

`--changed` limits tests (tier-1 Rust journey cases included) to crates the branch affects and
their reverse dependencies, and runs the tier-2 `journey-boot gate` only when
`gate_journeys.journey_needed` sees session code change; without it the whole workspace and the
tier-2 cases run. A clean tree that already passed a stage with the same inputs skips it (see
`gate_cache.py`); `--no-cache` forces every stage. Output is at most five lines
(`gate_summary.py`); failure excerpts go to `.target/logs/gate-summary.log`, stage logs to
`.target/logs/gate-*.log`, seconds to `.target/logs/timings.tsv`. Exit 0 only when every
stage passed.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from importlib.machinery import SourceFileLoader
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/checks"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from gate_cache import LINT_COMMAND, GateCache
from gate_flaky import recover
from gate_journeys import journey_needed
from gate_summary import render
from run_timing import record

TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or ".target")
LOGS = TARGET / "logs"


def cpu_split():
    """(journey CPUs, other CPUs), or None on hosts under four CPUs.

    Journeys are wait-bound, so by default they get every CPU and crate tests share them
    (None means unpinned). GATE_CPU_SPLIT=1 restores two reserved CPUs for the journeys.
    """
    cpus = sorted(os.sched_getaffinity(0))

    if len(cpus) < 4:
        return None

    if os.environ.get("GATE_CPU_SPLIT") == "1":
        return cpus[:2], cpus[2:]

    return None, None


def pinned(command, cpus):
    return ["taskset", "-c", ",".join(map(str, cpus)), *command] if cpus else command


def execute(name, command, cpus):
    """Run one stage with its output in a log. Return (exit code, seconds, log)."""
    LOGS.mkdir(parents=True, exist_ok=True)
    log = LOGS / f"gate-{name}.log"
    start = time.monotonic()

    with log.open("wb") as out:
        code = subprocess.run(
            pinned(command, cpus), cwd=ROOT, stdin=subprocess.DEVNULL, stdout=out, stderr=out
        ).returncode

    seconds = time.monotonic() - start
    record(TARGET, f"gate-{name}", seconds, code)

    return code, seconds, log


def stages(args, changes):
    plan = {"lint": LINT_COMMAND}
    plan["tests"] = [
        "python3",
        "scripts/dev/test-crates.py",
        *(["--changed"] if args.changed else []),
    ]

    if journey_needed(changes):
        plan["journey"] = ["just", "journey"]

    return {name: command for name, command in plan.items() if name not in args.skip}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--changed", action="store_true")
    parser.add_argument("--no-cache", action="store_true")
    parser.add_argument("--skip", action="append", default=[], choices=["lint", "tests", "journey"])
    args = parser.parse_args()
    start = time.monotonic()

    from scope import branch_changes

    changes = branch_changes() if args.changed else None
    plan = stages(args, changes)
    cache = GateCache(TARGET / "gate-cache", enabled=not args.no_cache)
    results = {}
    runnable = {}

    for name, command in plan.items():
        entry = cache.hit(name, command)

        if entry:
            results[name] = (0, 0.0, None, f"cached (passed in {entry['seconds']} s)")
        else:
            runnable[name] = command

    split = cpu_split()
    slots = {"journey": split[0] if split else None}
    others = split[1] if split else None

    def work(name):
        cpus = slots.get(name, others)
        code, seconds, log = execute(name, runnable[name], cpus)
        note = ""

        if code and name == "journey":
            start = time.monotonic()
            passed, flaky, _ = recover(log, LOGS, cpus, ROOT)
            seconds += time.monotonic() - start

            if passed:
                code, note = 0, f"FLAKY {', '.join(flaky)}"

        if not code and not note:
            cache.record(name, plan[name], seconds)

        return name, (code, seconds, log, note)

    # Sequential on small hosts: pinned journeys need quiet CPUs.
    with ThreadPoolExecutor(max_workers=max(1, len(runnable)) if split else 1) as pool:
        results.update(pool.map(work, runnable))

    ordered = {name: results[name] for name in plan}
    status = next((code for code, *_ in ordered.values() if code), 0)
    scope = "changed" if args.changed else "full"
    skipped = [name for name in ("lint", "tests", "journey") if name not in plan]
    verdict = "ok" if not status else "FAILED"
    details = LOGS / "gate-summary.log"
    lines, detail = render(verdict, scope, time.monotonic() - start, skipped, ordered, details)
    LOGS.mkdir(parents=True, exist_ok=True)
    details.write_text("\n".join([*lines, *detail]) + "\n")
    print("\n".join(lines))

    return status


if __name__ == "__main__":
    sys.exit(main())
