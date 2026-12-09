#!/usr/bin/env python3
"""Schedule the independent stages of the check gate."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
from time import monotonic

from check_gate_cache import PassedSuites, test_artifacts
from gate_cache import lint_passed
from run_timing import record

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "lib"))
from bench_slot import format_cpu_list, physical_cores

# One "name seconds" entry per finished stage, printed in the closing summary line.
STAGE_SUMMARIES = []


def record_timing(name, seconds, code):
    record(os.environ.get("CARGO_TARGET_DIR") or ".target", name, seconds, code)


def allowed_cores():
    """Keep SMT siblings together when reserving and sharing CPUs."""
    allowed = os.sched_getaffinity(0)
    topology = {cpu: min(siblings) for siblings in physical_cores() for cpu in siblings}
    cores = {}

    for cpu in sorted(allowed):
        cores.setdefault(topology.get(cpu, cpu), set()).add(cpu)

    return dict(sorted(cores.items()))


def target_directory():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
    )
    return Path(json.loads(metadata)["target_directory"])


def reserve_gate(stack, target, cores):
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


def start_stage(cpus, recipes, *, capture=False, dependencies=False):
    start = monotonic()
    options = [] if dependencies else ["--no-deps"]
    process = subprocess.Popen(
        ["taskset", "-c", format_cpu_list(cpus), "just", *options, *recipes],
        stdout=subprocess.PIPE if capture else None,
    )

    return start, process


def finish_stage(name, start, process):
    with process:
        stdout, _ = process.communicate()

    elapsed = monotonic() - start
    failure = f" exit {process.returncode}" if process.returncode else ""
    STAGE_SUMMARIES.append(f"{name} {elapsed:.1f} s{failure}")
    record_timing(f"check-{name.replace(' ', '-')}", elapsed, process.returncode)

    return subprocess.CompletedProcess(process.args, process.returncode, stdout)


def stage(name, cpus, *recipes, capture=False, dependencies=False):
    return finish_stage(
        name, *start_stage(cpus, recipes, capture=capture, dependencies=dependencies)
    )


def run_suites(target, cpus, builds, cache):
    result = stage("journey", cpus, "journey")

    if result.returncode:
        return result.returncode

    execution_cpus = os.sched_getaffinity(0) if all(job.done() for job in builds) else cpus
    test_key = None

    if cache.enabled:
        result = stage("test artifacts", execution_cpus, "workspace-test-artifacts", capture=True)

        if result.returncode:
            sys.stdout.buffer.write(result.stdout)
            return result.returncode

        try:
            artifacts = test_artifacts(result.stdout)
        except (ValueError, KeyError) as error:
            print(f"check cache unavailable: {error}", file=sys.stderr)
        else:
            if artifacts:
                test_key = cache.key("workspace", execution_cpus, artifacts)

    if cache.hit(test_key):
        return 0

    result = stage("workspace tests", execution_cpus, "workspace-tests")

    if not result.returncode:
        cache.passed(test_key)

    return result.returncode


def run_gate(target, cores, cache):
    # Reserve two physical cores for paced flows while Cargo compiles on the other cores.
    # A single physical core cannot run timed fixtures beside a compiler.
    count = min(2, len(cores) // 2)
    groups = list(cores.values())
    build_cpus = set().union(*groups[count:])
    test_cpus = set().union(*groups[:count]) or build_cpus

    with ThreadPoolExecutor(max_workers=3 if count else 1) as pool:
        release = pool.submit(finish_stage, "release", *start_stage(build_cpus, ("build",)))
        # `just gate` already ran lint-preflight on this exact clean tree: do not repeat it.
        done = cache.enabled and lint_passed(target / "gate-cache")
        recipes = ("lint-format", "check-packages") if done else ("check-preflight",)
        preflight = pool.submit(stage, "preflight", build_cpus, *recipes, dependencies=not done)
        lint = pool.submit(stage, "Clippy", build_cpus, "lint-clippy")
        builds = (release, preflight, lint)

        if not count:
            for job in builds:
                job.result()

        suites = run_suites(target, test_cpus, builds, cache)
        statuses = [job.result().returncode for job in builds]

    return next((status for status in [*statuses, suites] if status), 0)


def main():
    start = monotonic()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--local", action="store_true", help="run without shared locks or cache")
    args = parser.parse_args()
    target = target_directory()
    cores = allowed_cores()

    with ExitStack() as locks:
        if not args.local:
            waited = reserve_gate(locks, target, cores)
            STAGE_SUMMARIES.append(f"queue {waited:.1f} s")

        cache = PassedSuites(target, enabled=not args.local)
        status = run_gate(target, cores, cache)

        STAGE_SUMMARIES.extend(cache.outcomes)

        if not status:
            cache.commit()

    # One line replaces a line per stage: stage timings, then the total and exit status.
    verdict = "ok" if not status else f"FAILED (exit {status})"
    print(
        f"check {verdict}: {monotonic() - start:.1f} s; {', '.join(STAGE_SUMMARIES)}",
        file=sys.stderr,
    )

    return status


if __name__ == "__main__":
    sys.exit(main())
