"""Run journey cases in parallel sandboxed workers and summarize the results."""

import fcntl
import json
import os
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from itertools import count as counter
from pathlib import Path

import captures
import metrics
from desktop import CASES
from failure_report import report
from log_guard import assert_sandbox_log_isolation
import output_variants
import timing_table
import vclock
from session_env import PANEL_CASES, worker_env
from visuals import TIMEOUT_SCALE

HOST = Path(__file__).with_name("host.py")
# JOURNEY_TIMING=N prints each run's wall time and its N slowest steps.
TIMING = int(os.environ.get("JOURNEY_TIMING", "0"))


# Cases that still run on the software renderer beside Vulkan: what only the CPU compose path
# does today. It is deleted in Phase 3; these go with it or move to Vulkan.
SOFTWARE_CASES = {
    "hdr-identity": "veiled capture frames and the translucent HDR pointer",
    "hdr-parity": "mixed HDR and SDR outputs",
    "wallpaper": "fallback boot: a session without usable Vulkan",
}


def default_workers():
    """One sandboxed desktop per CPU (cases are wait-bound), shared machine-wide.

    JOURNEY_CPUS_PER_DESKTOP=2 restores the old one-per-two-CPUs cap.
    """
    per = max(1, int(os.environ.get("JOURNEY_CPUS_PER_DESKTOP", "1")))

    return max(2, len(os.sched_getaffinity(0)) // per)


def lavapipe_threads():
    """Lavapipe rasterizer threads per desktop: JOURNEY_LP_THREADS, else the sweep's choice."""
    return os.environ.get("JOURNEY_LP_THREADS", "2")


def workers():
    if value := os.environ.get("JOURNEY_WORKERS"):
        return int(value)

    return default_workers()


@contextmanager
def machine_slot(index, label):
    """Hold one of the machine-wide desktop slots shared by every journey invocation.

    Concurrent suites from several worktrees would otherwise stack desktops past the
    host's memory. Each slot is a lock file; a run takes the first free one, or blocks
    in flock on its own slot until that run ends.
    """
    root = Path(os.environ.get("XDG_RUNTIME_DIR") or tempfile.gettempdir()) / "stilra-journey-slots"
    root.mkdir(mode=0o700, exist_ok=True)
    count = default_workers()
    files = []

    try:
        for offset in range(count):
            slot = open(root / str((index + offset) % count), "w")
            files.append(slot)

            try:
                fcntl.flock(slot, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                continue

            yield
            return

        print(f"{label} waiting for a free journey slot ({count} in use)", flush=True)
        fcntl.flock(files[0], fcntl.LOCK_EX)
        yield
    finally:
        for slot in files:
            slot.close()


class Durations:
    """Wall times of earlier passing runs, keyed by renderer, case and variant options."""

    def __init__(self, path):
        self.path = path

        try:
            self.seconds = json.loads(path.read_text())
        except (OSError, ValueError):
            self.seconds = {}

    @staticmethod
    def key(job):
        case, renderer, *options = job
        return " ".join((renderer, case, *options))

    def estimate(self, job):
        # Unmeasured runs go first: they may be the longest.
        return self.seconds.get(self.key(job), float("inf"))

    def save(self, plan, runs, phases, wall):
        for job, (status, *_, elapsed) in zip(plan, runs, strict=True):
            if not status:
                self.seconds[self.key(job)] = round(elapsed, 1)

        # `_meta` is not a run key: per-run setup/case/teardown seconds plus the machine and scale.
        self.seconds["_meta"] = {
            "build_seconds": float(os.environ.get("JOURNEY_BUILD_SECONDS") or 0),
            "cpus": len(os.sched_getaffinity(0)),
            "timeout_scale": TIMEOUT_SCALE,
            "workers": workers(),
            "wall_seconds": round(wall, 1),
            "phases": phases,
        }

        self.path.write_text(json.dumps(self.seconds, indent=0, sort_keys=True))


def suite(binaries, cases):
    from concurrent.futures import ThreadPoolExecutor

    cases, request = captures.request(cases, binaries)
    cases, measured = metrics.request(cases, binaries)
    cases = cases or list(CASES)

    if missing := set(cases) - CASES.keys():
        sys.exit(f"unknown journey cases: {sorted(missing)}")

    target = binaries.parent
    renderers = os.environ.get("JOURNEY_RENDERERS", "vulkan").split(",")

    if set(renderers) - {"software", "vulkan"}:
        sys.exit(f"unknown renderers: {renderers}")

    if "logs" in cases:
        assert_sandbox_log_isolation()

    slots = counter()
    runs_started = counter()

    def isolate(case, renderer, *options):
        run = next(runs_started)
        sandbox_options = []

        if case in PANEL_CASES:
            sandbox_options = ["--appimage-runtime", binaries / "examples/flow-client"]

        argv = [
            "scripts/dev/sandbox",
            *sandbox_options,
            "env",
            f"LP_NUM_THREADS={lavapipe_threads()}",
            sys.executable,
            HOST,
            "--worker",
            binaries,
            renderer,
            case,
            *options,
            *request.options,
            *vclock.options(),
            *measured.options(run),
        ]

        variant = "".join(f" {option[2:]}" for option in options)

        # A passing run prints nothing: setup and timing lines only matter beside a failure.
        with (
            machine_slot(next(slots), f"{renderer} {case}{variant}"),
            tempfile.TemporaryFile() as logs,
            tempfile.TemporaryFile() as progress,
        ):
            started = time.monotonic()

            try:
                result = subprocess.run(
                    argv,
                    env=worker_env(case),
                    stdout=progress,
                    stderr=logs,
                    timeout=(90 * TIMEOUT_SCALE + 30) * 2,
                )
            except subprocess.TimeoutExpired:
                # The worker's own faulthandler backstop failed: report instead of hanging.
                logs.write(b"journey worker exceeded its hard timeout and was killed\n")
                result = subprocess.CompletedProcess(argv, 124)

            elapsed = time.monotonic() - started
            label = f"{renderer} {case}{variant}"
            phases[label] = {"wall": round(elapsed, 2), "status": result.returncode}
            progress.seek(0)

            for row in progress.read().decode(errors="replace").splitlines():
                if row.startswith("journey-phases "):
                    phases[label].update(
                        (name, float(value))
                        for name, value in (field.split("=") for field in row.split()[1:])
                    )

            if result.returncode:
                progress.seek(0)
                logs.seek(0)
                # Failure crops live in the worker's view of the build output.
                output = logs.read().replace(b"/workspace/.target/", os.fsencode(target) + b"/")
                report(renderer, case + variant, result.returncode, progress.read(), output)
            elif TIMEOUT_SCALE > 1 or TIMING:
                print(f"{renderer} {case}{variant} passed in {elapsed:.1f} s", flush=True)

            if TIMING:
                logs.seek(0)
                steps = [line.split(b" ", 2) for line in logs if line.startswith(b"journey-step ")]

                for _, seconds, name in sorted(steps, key=lambda step: -float(step[1]))[:TIMING]:
                    label = name.decode().strip()
                    print(f"  {renderer} {case}{variant} {float(seconds):6.2f} s {label}")

            measured.finish(f"{renderer} {case}{variant}", run, result.returncode)

            return result.returncode, renderer, case, elapsed

    started = time.monotonic()
    phases = {}

    plan = [(case, renderer) for case in cases for renderer in renderers]

    if "software" not in renderers:
        plan.extend((case, "software") for case in SOFTWARE_CASES if case in cases)

    plan.extend(output_variants.parallel(cases, renderers))
    plan.extend(request.variants(cases, renderers))
    plan *= measured.repeat
    durations = Durations(target / "journey-durations.json")

    with ThreadPoolExecutor(max_workers=workers()) as pool:
        # Longest runs start first so the suite ends near its slowest run, not after a long tail.
        plan.sort(key=durations.estimate, reverse=True)
        runs = list(pool.map(lambda job: isolate(*job), plan))

    durations.save(plan, runs, phases, time.monotonic() - started)

    # Keep other journeys off this worker's CPUs and GPU during the cadence gate.
    if "windows" in cases and "vulkan" in renderers:
        runs.append(isolate("windows", "vulkan", "--wide"))

    failed = any(status for status, *_ in runs)
    build = float(os.environ.get("JOURNEY_BUILD_SECONDS") or 0)
    timing_table.report(target, phases, time.monotonic() - started, build)
    request.collect()
    measured.report()

    if not failed:
        _, renderer, case, slowest = max(runs, key=lambda run: run[3])
        print(
            f"journey ok: {len(runs)} runs in {time.monotonic() - started:.1f} s, "
            f"slowest {renderer} {case} {slowest:.1f} s"
        )

    return int(failed)
