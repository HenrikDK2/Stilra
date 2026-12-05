"""Claim a pinned CPU slot so several benchmarks can run at once.

A slot is two physical cores (four logical CPUs, both SMT siblings of each core). The first
cores stay free for builds, checks and agents. A bench holds a per-slot lock file for its whole
life and pins itself with `sched_setaffinity`; children (wm, clients, wallpaper) inherit the pin.
GPU, memory bandwidth and L3 stay shared between slots.

    WM_BENCH_SLOT unset   take the first compatible free slot when this request reaches the head
    WM_BENCH_SLOT=<n>     claim slot n
    WM_BENCH_SLOT=none    exclusive whole-machine mode: waits for every slot bench, blocks new ones

Example:

    from bench_slot import claim

    claim()  # after the cargo build, before starting any wm
"""

from contextlib import contextmanager
import fcntl
import os
from pathlib import Path
import sys
import time

LOCK_DIRECTORY = os.environ.get("WM_BENCH_LOCK_DIR", "/tmp")
MACHINE_LOCK = f"{LOCK_DIRECTORY}/wm-bench.lock"
SLOT_LOCK = f"{LOCK_DIRECTORY}/wm-bench-slot-{{}}.lock"
QUEUE_LOCK = f"{LOCK_DIRECTORY}/wm-bench-queue.lock"
QUEUE_DIRECTORY = Path(LOCK_DIRECTORY) / "wm-bench-queue"
QUEUE_POLL_SECONDS = 0.05
CORES_PER_SLOT = 2
ACTIVE = "WM_BENCH_SLOT_ACTIVE"
SELECTOR = "WM_BENCH_SLOT"
EXCLUSIVE = "none"
TOPOLOGY = "/sys/devices/system/cpu/cpu[0-9]*/topology/thread_siblings_list"

# Open lock files; closing one would release it, so they live until the process exits.
held = []


def parse_cpu_list(text):
    """Parse a kernel CPU list such as `0,8` or `4-7,12-15` into a set."""
    cpus = set()

    for part in text.strip().split(","):
        low, _, high = part.partition("-")
        cpus.update(range(int(low), int(high or low) + 1))

    return cpus


def format_cpu_list(cpus):
    return ",".join(str(cpu) for cpu in sorted(cpus))


def physical_cores():
    """Return every physical core, lowest first, each as the set of its logical CPUs."""
    cores = {}

    for path in Path("/").glob(TOPOLOGY.lstrip("/")):
        siblings = frozenset(parse_cpu_list(path.read_text()))
        cores[min(siblings)] = siblings

    return [cores[first] for first in sorted(cores)]


def slots():
    """Split the cores into slots; the leading cores stay reserved (slots = cores / 2 - 1).

    Slots shrink to the CPUs in the inherited affinity mask (for example the owner's desktop
    core is excluded); a slot left with no CPU is dropped.
    """
    allowed = os.sched_getaffinity(0)
    cores = physical_cores()
    count = len(cores) // CORES_PER_SLOT - 1
    first = len(cores) - count * CORES_PER_SLOT
    result = {}

    for index in range(max(count, 0)):
        start = first + index * CORES_PER_SLOT
        cpus = set().union(*cores[start : start + CORES_PER_SLOT]) & allowed

        if cpus:
            result[index] = cpus

    return result


def lock(path, operation):
    """Open `path` and flock it; returns None instead of blocking when `operation` has LOCK_NB."""
    handle = open(path, "a")

    try:
        fcntl.flock(handle, operation)
    except BlockingIOError:
        handle.close()
        return None

    return handle


@contextmanager
def ticket():
    """Reserve a FIFO position. The kernel drops the ticket lock on process death."""
    with lock(QUEUE_LOCK, fcntl.LOCK_EX):
        QUEUE_DIRECTORY.mkdir(exist_ok=True)
        sequence = max((int(path.name) for path in QUEUE_DIRECTORY.iterdir()), default=0) + 1
        path = QUEUE_DIRECTORY / str(sequence)
        owner = lock(path, fcntl.LOCK_EX)

    try:
        yield path
    finally:
        with lock(QUEUE_LOCK, fcntl.LOCK_EX):
            path.unlink()
            owner.close()


def at_head(own):
    """Called under the queue lock. Reap abandoned tickets before checking our turn."""
    for path in sorted(QUEUE_DIRECTORY.iterdir(), key=lambda entry: int(entry.name)):
        if path == own:
            return True

        if stale := lock(path, fcntl.LOCK_EX | fcntl.LOCK_NB):
            with stale:
                path.unlink()
        else:
            return False

    raise RuntimeError("benchmark ticket disappeared")


def try_claim(candidates):
    mode = fcntl.LOCK_SH if candidates else fcntl.LOCK_EX
    machine = lock(MACHINE_LOCK, mode | fcntl.LOCK_NB)

    if machine is None:
        return None

    if not candidates:
        held.append(machine)
        return EXCLUSIVE

    for index in candidates:
        if slot := lock(SLOT_LOCK.format(index), fcntl.LOCK_EX | fcntl.LOCK_NB):
            held.extend((machine, slot))
            return index

    machine.close()

    return None


def claim_queued(candidates):
    start = time.monotonic()
    announced = False

    with ticket() as own:
        while True:
            with lock(QUEUE_LOCK, fcntl.LOCK_EX):
                if at_head(own) and (index := try_claim(candidates)) is not None:
                    return index, time.monotonic() - start

            if not announced:
                print(f"bench pid {os.getpid()} queued for slot", file=sys.stderr, flush=True)
                announced = True

            time.sleep(QUEUE_POLL_SECONDS)


def claim(exclusive=False):
    """Claim a slot and pin to it, or take the whole machine; call after builds, before wm starts.

    Idempotent: a bench started by another bench inherits the parent's claim.
    Pass `exclusive=True` for scenarios too shared-resource heavy to measure beside others.
    """
    if os.environ.get(ACTIVE):
        return

    selector = os.environ.get(SELECTOR, "")
    available = slots()

    if exclusive or selector == EXCLUSIVE:
        candidates = ()
    elif selector:
        choice = int(selector)

        if choice not in available:
            raise SystemExit(f"bench slot {choice} unavailable in current CPU affinity")

        candidates = (choice,)
    else:
        candidates = tuple(available)

    index, elapsed = claim_queued(candidates)
    os.environ[ACTIVE] = str(index)

    if index == EXCLUSIVE:
        print(f"bench slot: exclusive, waited {elapsed:.3f}s", file=sys.stderr, flush=True)
        return

    os.sched_setaffinity(0, available[index])
    cpus = format_cpu_list(available[index])
    print(f"bench slot {index}: cpus {cpus}, waited {elapsed:.3f}s", file=sys.stderr, flush=True)
