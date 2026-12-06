"""Single-owner deadlines for benchmark drivers."""

from contextlib import contextmanager
import os
import signal
import sys
import time

from bench_slot import ACTIVE, SELECTOR, claim


@contextmanager
def phase(label):
    """Log the elapsed wall time of a benchmark phase to stderr."""
    start = time.monotonic()

    try:
        yield
    finally:
        print(f"bench {label}: {time.monotonic() - start:.3f}s", file=sys.stderr, flush=True)


def claim_timed():
    """Announce the request before blocking and print the elapsed wait after acquiring."""
    if os.environ.get(ACTIVE) not in (None, "", "none"):
        return

    selector = os.environ.get(SELECTOR) or "auto"
    print(f"bench pid {os.getpid()} waiting for slot {selector}", file=sys.stderr, flush=True)

    with phase("slot wait"):
        claim()


@contextmanager
def scenario_deadline(seconds, *, label):
    """Raise TimeoutError if a main-thread scenario exceeds its time budget.

    Example: with scenario_deadline(10, label="capture benchmark"):
                 capture_one_frame()
    """
    if seconds <= 0:
        raise ValueError("scenario deadline must be positive")

    if any(signal.getitimer(signal.ITIMER_REAL)):
        raise RuntimeError("a scenario deadline is already armed")

    def stalled(*_):
        raise TimeoutError(f"{label} stalled")

    previous = signal.signal(signal.SIGALRM, stalled)

    try:
        signal.alarm(seconds)
        yield
    finally:
        signal.alarm(0)
        signal.signal(signal.SIGALRM, previous)
