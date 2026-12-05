"""Run independent Linux interaction flows in parallel and enforce wall budgets.

Set WM_FLOW_TIMINGS=1 to print passing flow timings.
"""

from fnmatch import fnmatchcase
import math
import multiprocessing
import os
import signal
import time
import traceback

BUDGETS = {
    "wallpaper-slideshow-*": 2.5,  # pending wallpaper-opt
    "wallpaper-formats": 1.0,  # pending wallpaper-opt
}


def timeout(*_):
    raise TimeoutError("interaction flow stalled")


def init_worker(flows):
    global registry
    registry = flows
    signal.signal(signal.SIGALRM, timeout)


def timed_flow(name):
    start = time.monotonic()
    passed = False

    try:
        signal.alarm(12)
        registry[name]()
        passed = True
    except Exception:
        traceback.print_exc()
    finally:
        signal.alarm(0)

    return name, time.monotonic() - start, passed


def run(flows, names):
    names = names or list(flows)
    unknown = set(names) - flows.keys()

    if unknown:
        raise SystemExit(f"Unknown flow: {', '.join(sorted(unknown))}")

    scale = float(os.environ.get("WM_FLOW_BUDGET_SCALE", 1))

    if not math.isfinite(scale) or scale <= 0:
        raise SystemExit("WM_FLOW_BUDGET_SCALE must be positive and finite")

    ctx = multiprocessing.get_context("fork")
    # Each worker inherits the registry, including local flow callables.
    # The pacing flow measures wall-clock deadlines under full-output damage.
    # Run it apart from flows that saturate the pixel workers.
    timings = []

    for group in ([n for n in names if n != "pace"], [n for n in names if n == "pace"]):
        if group:
            # Each flow runs a compositor, clients and render threads, so one
            # flow already uses several cores. A worker per core slowed every
            # flow 2-3x (measured, 16 cores, slowest flow: 190 workers 1.4 s,
            # 16 workers 0.75 s, 4 workers 0.5 s; whole run 4.9 s).
            workers = min(len(group), max(2, len(os.sched_getaffinity(0)) // 4))

            with ctx.Pool(workers, initializer=init_worker, initargs=(flows,)) as pool:
                timings.extend(pool.map(timed_flow, group, chunksize=1))

    verbose = os.environ.get("WM_FLOW_TIMINGS") == "1"
    failures = 0

    for name, elapsed, passed in timings:
        budget = (
            next((limit for pattern, limit in BUDGETS.items() if fnmatchcase(name, pattern)), 0.5)
            * scale
        )
        over_budget = elapsed > budget

        if not passed or over_budget:
            failures += 1
            message = f"FAILED {name}: {elapsed:.2f} s, budget {budget:.2f} s"

            if over_budget:
                message += " — tests must not wait on real time"

            print(message)
        elif verbose:
            print(f"{name}: {elapsed:.2f} s")

    if verbose and not failures:
        slowest = sorted(timings, key=lambda row: row[1], reverse=True)[:3]
        print("Slowest: " + ", ".join(f"{n} {t:.2f} s" for n, t, _ in slowest))

    print(f"Flows: {len(timings) - failures} passed, {failures} failed")

    return int(failures > 0)
