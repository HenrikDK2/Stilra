"""Run journey cases in parallel sandboxed workers and summarize the results."""

import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import captures
from desktop import CASES
from failure_report import report
from log_guard import assert_sandbox_log_isolation
import output_variants
from session_env import worker_env
from visuals import TIMEOUT_SCALE

HOST = Path(__file__).with_name("host.py")


def suite(binaries, cases):
    from concurrent.futures import ThreadPoolExecutor

    cases, request = captures.request(cases, binaries)
    cases = cases or list(CASES)

    if missing := set(cases) - CASES.keys():
        sys.exit(f"unknown journey cases: {sorted(missing)}")

    target = binaries.parent
    renderers = os.environ.get("JOURNEY_RENDERERS", "software,vulkan").split(",")

    if set(renderers) - {"software", "vulkan"}:
        sys.exit(f"unknown renderers: {renderers}")

    if "logs" in cases:
        assert_sandbox_log_isolation()

    def isolate(case, renderer, *options):
        sandbox_options = []

        if case == "panel-dashboard":
            sandbox_options = ["--appimage-runtime", binaries / "examples/flow-client"]

        argv = [
            "scripts/dev/sandbox",
            *sandbox_options,
            sys.executable,
            HOST,
            "--worker",
            binaries,
            renderer,
            case,
            *options,
            *request.options,
        ]

        # A passing run prints nothing: setup and timing lines only matter beside a failure.
        with tempfile.TemporaryFile() as logs, tempfile.TemporaryFile() as progress:
            started = time.monotonic()
            result = subprocess.run(argv, env=worker_env(case), stdout=progress, stderr=logs)
            elapsed = time.monotonic() - started
            variant = "".join(f" {option[2:]}" for option in options)

            if result.returncode:
                progress.seek(0)
                logs.seek(0)
                # Failure crops live in the worker's view of the build output.
                output = logs.read().replace(b"/workspace/.target/", os.fsencode(target) + b"/")
                report(renderer, case + variant, result.returncode, progress.read(), output)
            elif TIMEOUT_SCALE > 1:
                print(f"{renderer} {case}{variant} passed in {elapsed:.1f} s", flush=True)

            return result.returncode, renderer, case, elapsed

    started = time.monotonic()

    with ThreadPoolExecutor(max_workers=int(os.environ.get("JOURNEY_WORKERS", "2"))) as pool:
        jobs = [pool.submit(isolate, case, renderer) for case in cases for renderer in renderers]

        jobs.extend(
            pool.submit(isolate, *variant) for variant in output_variants.parallel(cases, renderers)
        )
        jobs.extend(pool.submit(isolate, *job) for job in request.variants(cases, renderers))

        runs = [job.result() for job in jobs]

    # Keep other journeys off this worker's CPUs and GPU during the cadence gate.
    if "windows" in cases and "vulkan" in renderers:
        runs.append(isolate("windows", "vulkan", "--wide"))

    failed = any(status for status, *_ in runs)
    request.collect()

    if not failed:
        _, renderer, case, slowest = max(runs, key=lambda run: run[3])
        print(
            f"journey ok: {len(runs)} runs in {time.monotonic() - started:.1f} s, "
            f"slowest {renderer} {case} {slowest:.1f} s"
        )

    return int(failed)
