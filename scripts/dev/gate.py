#!/usr/bin/env python3
"""Single gate: lint, affected tests and journeys in parallel slots, one summary.

    scripts/dev/gate.py [--changed] [--no-cache] [--skip STAGE]...

`--changed` limits tests to crates the branch affects and journeys to the cases
`gate_journeys.journey_cases` selects; without it the whole workspace and the full journey
suite run. A clean tree that already passed a stage with the same inputs skips it (see
`gate_cache.py`); `--no-cache` forces every stage. Stage logs: `.target/logs/gate-*.log`;
seconds also land in `.target/logs/timings.tsv`. Exit 0 only when every stage passed.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from importlib.machinery import SourceFileLoader
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/checks"))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from gate_cache import LINT_COMMAND, GateCache
from gate_journeys import journey_cases
from run_timing import record

TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or ".target")
LOGS = TARGET / "logs"
FAILURE = re.compile(r"(?i)\b(?:FAIL|FAILED|error|panicked|SIGABRT|TIMEOUT)\b")


def cpu_split():
    """Two CPUs reserved for the paced journeys when there are at least four, else None."""
    cpus = sorted(os.sched_getaffinity(0))

    if len(cpus) < 4:
        return None

    return cpus[:2], cpus[2:]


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


def failure_lines(log, limit=12):
    lines = log.read_text(errors="replace").splitlines()

    if len(lines) <= limit:
        return lines

    hits = [line.rstrip()[:160] for line in lines if FAILURE.search(line)]

    return (hits or lines)[-limit:]


def stages(args, changes):
    plan = {"lint": LINT_COMMAND}
    plan["tests"] = [
        "python3",
        "scripts/dev/test-crates.py",
        *(["--changed"] if args.changed else []),
    ]
    cases = journey_cases(changes) if args.changed else None

    if cases != []:
        plan["journey"] = ["just", "journey", *(cases or [])]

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
        code, seconds, log = execute(name, runnable[name], slots.get(name, others))

        if not code:
            cache.record(name, plan[name], seconds)

        return name, (code, seconds, log, "")

    # Sequential on small hosts: pinned journeys need quiet CPUs.
    with ThreadPoolExecutor(max_workers=max(1, len(runnable)) if split else 1) as pool:
        results.update(pool.map(work, runnable))

    status = 0
    rows = []

    for name in plan:
        code, seconds, log, note = results[name]
        status = status or code
        state = note.split(" ")[0] if note else ("ok" if not code else f"FAILED exit {code}")
        rows.append(f"  {name:8} {state:14} {seconds:7.1f} s  {log or note}")

        if code:
            rows.extend(f"      {line}" for line in failure_lines(log))

    scope = "changed" if args.changed else "full"
    skipped = [name for name in ("lint", "tests", "journey") if name not in plan]
    verdict = "ok" if not status else "FAILED"
    print(
        f"gate {verdict} ({scope}): {time.monotonic() - start:.1f} s"
        + (f"; no {', '.join(skipped)}" if skipped else "")
    )
    print("\n".join(rows))

    return status


if __name__ == "__main__":
    sys.exit(main())
