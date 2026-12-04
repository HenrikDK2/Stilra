"""Run independent Linux interaction flows in parallel and enforce wall budgets."""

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
    "picker-*": 1.5,  # pending picker-opt: wm, wm-portal and dbus-daemon start per flow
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
            with ctx.Pool(len(group), initializer=init_worker, initargs=(flows,)) as pool:
                timings.extend(pool.map(timed_flow, group))

    ok = True

    for name, elapsed, passed in timings:
        budget = (
            next((limit for pattern, limit in BUDGETS.items() if fnmatchcase(name, pattern)), 0.5)
            * scale
        )
        message = f"{name}: {elapsed:.2f} s"

        if elapsed > budget:
            message += f", budget {budget:.2f} s — tests must not wait on real time"
            passed = False

        print(message)
        ok &= passed

    if ok:
        slowest = sorted(timings, key=lambda row: row[1], reverse=True)[:3]
        print("Slowest: " + ", ".join(f"{n} {t:.2f} s" for n, t, _ in slowest))

    return 0 if ok else 1
