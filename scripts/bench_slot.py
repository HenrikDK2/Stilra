"""Claim a pinned CPU slot so several benchmarks can run at once.

A slot is two physical cores (four logical CPUs, both SMT siblings of each core). The first
cores stay free for builds, checks and agents. A bench holds a per-slot lock file for its whole
life and pins itself with `sched_setaffinity`; children (wm, clients, wallpaper) inherit the pin.
GPU, memory bandwidth and L3 stay shared between slots.

    WM_BENCH_SLOT unset   claim the first free slot, block only when every slot is taken
    WM_BENCH_SLOT=<n>     claim slot n
    WM_BENCH_SLOT=none    exclusive whole-machine mode: waits for every slot bench, blocks new ones

Example:

    from bench_slot import claim

    claim()  # after the cargo build, before starting any wm
"""

import fcntl
import os
from pathlib import Path
import sys

LOCK_DIRECTORY = os.environ.get("WM_BENCH_LOCK_DIR", "/tmp")
MACHINE_LOCK = f"{LOCK_DIRECTORY}/wm-bench.lock"
SLOT_LOCK = f"{LOCK_DIRECTORY}/wm-bench-slot-{{}}.lock"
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
    result = []

    for index in range(max(count, 0)):
        start = first + index * CORES_PER_SLOT
        cpus = set().union(*cores[start : start + CORES_PER_SLOT]) & allowed

        if cpus:
            result.append(cpus)

    return result


def lock(path, operation):
    """Open `path` and flock it; returns None instead of blocking when `operation` has LOCK_NB."""
    handle = open(path, "a")

    try:
        fcntl.flock(handle, operation)
    except BlockingIOError:
        handle.close()
        return None

    held.append(handle)

    return handle


def claim_exclusive():
    lock(MACHINE_LOCK, fcntl.LOCK_EX)
    os.environ[ACTIVE] = EXCLUSIVE
    print("bench slot: exclusive, whole machine", file=sys.stderr, flush=True)


def claim_slot(choice, available):
    """Take a free slot, or block on one when all are busy; pin this process to its CPUs."""
    lock(MACHINE_LOCK, fcntl.LOCK_SH)
    order = range(len(available)) if choice is None else [choice]

    for index in order:
        if lock(SLOT_LOCK.format(index), fcntl.LOCK_EX | fcntl.LOCK_NB):
            return index

    # Every candidate is taken: wait for one, spread by pid so waiters do not all queue on slot 0.
    index = order[os.getpid() % len(order)]
    lock(SLOT_LOCK.format(index), fcntl.LOCK_EX)

    return index


def claim(exclusive=False):
    """Claim a slot and pin to it, or take the whole machine; call after builds, before wm starts.

    Idempotent: a bench started by another bench inherits the parent's claim.
    Pass `exclusive=True` for scenarios too shared-resource heavy to measure beside others.
    """
    if os.environ.get(ACTIVE):
        return

    selector = os.environ.get(SELECTOR, "")
    available = slots()

    if exclusive or selector == EXCLUSIVE or not available:
        claim_exclusive()
        return

    choice = int(selector) if selector else None
    index = claim_slot(choice, available)
    os.sched_setaffinity(0, available[index])
    os.environ[ACTIVE] = str(index)
    cpus = format_cpu_list(available[index])
    print(f"bench slot {index}: cpus {cpus}", file=sys.stderr, flush=True)
