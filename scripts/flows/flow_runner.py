"""Run independent Linux interaction flows in parallel and enforce wall budgets.

Set WM_FLOW_TIMINGS=1 to print passing flow timings.
Set WM_FLOW_PHASES=1 to log per-flow phase durations in milliseconds.
"""

from contextlib import contextmanager, ExitStack
import fcntl
from fnmatch import fnmatchcase
import math
import multiprocessing
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import traceback
from unittest.mock import patch

from flow_session import BIN
import session_io
from bench_slot import physical_cores

BUDGETS = {
    "wallpaper-slideshow-*": 2.5,  # pending wallpaper-opt
    "wallpaper-formats": 1.0,  # pending wallpaper-opt
}
SOLO_FLOWS = {
    "nested",
    "pace",
    "panel-dashboard-actions",
    "signals",
}
SOLO_PREFIXES = ("animation-open-gpu", "greeter-", "kms-gpu-")


def timeout(*_):
    raise TimeoutError("interaction flow stalled")


def init_worker(flows, render_threads, assets):
    global registry
    registry = flows
    # Software Vulkan renders alongside wm and its clients in the same CPU mask.
    os.environ.setdefault("LP_NUM_THREADS", str(render_threads))
    os.environ.update(assets)
    signal.signal(signal.SIGALRM, timeout)


def timed_flow(name):
    start = time.monotonic()
    failure = None
    session_io.timings = {} if os.getenv("WM_FLOW_PHASES") == "1" else None

    try:
        signal.alarm(12)

        with TemporaryDirectory(prefix="wm-flow-state-") as directory:
            env = {"XDG_STATE_HOME": directory, "STILRA_LOG_DIR": f"{directory}/stilra/logs"}

            with patch.dict(os.environ, env):
                registry[name]()
    except Exception:
        failure = traceback.format_exc()
    finally:
        signal.alarm(0)

    return name, time.monotonic() - start, failure, session_io.timings


def report_phases(name, elapsed, phases):
    durations = [
        phases.get(phase, 0)
        for phase in ("wm_startup", "client_startup", "first_frame", "bus_startup", "trace")
    ]
    durations += [elapsed - sum(phases.values()), phases.get("teardown", 0), elapsed]
    print(f"PHASE {name} " + " ".join(f"{value * 1000:.1f}" for value in durations))


def first_x11_display():
    """Find a likely free display without probing the lock prefix in each wm."""
    lock = re.compile(r"\.X([1-9][0-9]{0,4})-lock").fullmatch

    with os.scandir("/tmp") as entries:
        occupied = {int(match[1]) for entry in entries if (match := lock(entry.name))}

    return next((number for number in range(1, 65536) if number not in occupied), 1)


@contextmanager
def reserve_flow_cpus():
    """Queue overlapping suites before their per-flow clocks start."""
    cpu_cores = {cpu: min(siblings) for siblings in physical_cores() for cpu in siblings}
    cores = sorted({cpu_cores.get(cpu, cpu) for cpu in os.sched_getaffinity(0)})

    with ExitStack() as locks:
        # A fixed order also handles suites whose CPU masks only partially overlap.
        for core in cores:
            handle = locks.enter_context(open(f"/tmp/wm-flow-{os.getuid()}-cpu-{core}.lock", "a"))

            try:
                fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                print(f"Flow suite waiting for physical core {core}", file=sys.stderr, flush=True)
                fcntl.flock(handle, fcntl.LOCK_EX)

        yield len(cores)


def run(flows, names, *, build=None):
    unknown = set(names) - flows.keys()

    if unknown:
        raise SystemExit(f"Unknown flow: {', '.join(sorted(unknown))}")

    scale = float(os.environ.get("WM_FLOW_BUDGET_SCALE", 1))

    if not math.isfinite(scale) or scale <= 0:
        raise SystemExit("WM_FLOW_BUDGET_SCALE must be positive and finite")

    if build is not None:
        build(flows, names)

    names = names or list(flows)
    ctx = multiprocessing.get_context("fork")
    # Keep CPU-heavy startup and repaint paths clear of competing fixtures.
    solo, parallel = [], []
    gpu_suite = os.getenv("WM_FLOW_GPU_SUITE") == "1"

    for name in names:
        exclusive = gpu_suite or name in SOLO_FLOWS or name.startswith(SOLO_PREFIXES)
        group = solo if exclusive else parallel
        group.append(name)

    timings = []

    with reserve_flow_cpus() as cores, TemporaryDirectory(prefix="wm-flow-assets-") as directory:
        # Two independent headless sessions overlap frame and protocol waits.
        # Dedicated GPU and pacing flows still use the full mask by themselves.
        logical_cpus = len(os.sched_getaffinity(0))
        workers = min(logical_cpus, max(2, min(cores, logical_cpus // 6)))
        # Keep font search roots stable so independent sessions can share the index.
        # Flows that exercise installed desktop entries or cold caches supply their own.
        shared = Path(directory)
        assets = {
            "XDG_CACHE_HOME": str(shared / "cache"),
            "XDG_DATA_HOME": str(shared / "data"),
            "XDG_DATA_DIRS": str(shared / "share"),
            "WM_TEST_X11_DISPLAY_START": str(first_x11_display()),
            # Keep Mesa's compiled shader cache across the separate flow suites.
            "MESA_SHADER_CACHE_DIR": os.getenv("MESA_SHADER_CACHE_DIR")
            or os.getenv("XDG_CACHE_HOME")
            or str(Path.home() / ".cache"),
        }
        font_scan = BIN / "examples" / "font_scan"

        if font_scan.is_file():
            subprocess.run(
                [font_scan], env=os.environ | assets, stdout=subprocess.DEVNULL, check=True
            )

        for group, limit, render_threads in ((parallel, workers, 2), (solo, 1, 4)):
            if group:
                with ctx.Pool(
                    min(len(group), limit),
                    initializer=init_worker,
                    initargs=(flows, render_threads, assets),
                ) as pool:
                    timings.extend(pool.map(timed_flow, group, chunksize=1))

    verbose = os.environ.get("WM_FLOW_TIMINGS") == "1"
    failures = 0

    if os.environ.get("WM_FLOW_PHASES") == "1":
        print(
            "Phases (ms): wm startup, client startup, first frame, bus startup, trace, "
            "wait/work, teardown, total"
        )

    for name, elapsed, failure, phases in timings:
        budget = (
            next((limit for pattern, limit in BUDGETS.items() if fnmatchcase(name, pattern)), 0.5)
            * scale
        )
        over_budget = elapsed > budget

        if failure is not None or over_budget:
            failures += 1
            message = f"FAILED {name}: {elapsed:.2f} s, budget {budget:.2f} s"

            if failure is not None:
                message += f" — flow raised an exception\n{failure.rstrip()}"
            elif over_budget:
                message += " — tests must not wait on real time"

            print(message)
        elif verbose:
            print(f"{name}: {elapsed:.2f} s")

        if phases is not None:
            report_phases(name, elapsed, phases)

    if verbose and not failures:
        slowest = sorted(timings, key=lambda row: row[1], reverse=True)[:3]
        print("Slowest: " + ", ".join(f"{n} {t:.2f} s" for n, t, _, _ in slowest))

    print(f"Flows: {len(timings) - failures} passed, {failures} failed")

    return int(failures > 0)
