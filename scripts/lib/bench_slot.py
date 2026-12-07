"""Claim a pinned CPU slot so several benchmarks can run at once.

A slot is one physical core with its SMT siblings. The first two cores stay free for the desktop.
A bench holds a per-slot lock file for its whole life and pins itself with `sched_setaffinity`;
its children (wm, clients, wallpaper) inherit the pin.
GPU, memory bandwidth and L3 stay shared between slots.

    WM_BENCH_SLOT unset   take the first free slot when no earlier request needs it
    WM_BENCH_SLOT=<n>     claim slot n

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
SLOT_LOCK = f"{LOCK_DIRECTORY}/wm-bench-slot-{{}}.lock"
PAIR_LOCK = f"{LOCK_DIRECTORY}/wm-bench-pair-{{}}.lock"
QUEUE_LOCK = f"{LOCK_DIRECTORY}/wm-bench-queue.lock"
# Old runners can use a separate FIFO with blank tickets.
QUEUE_DIRECTORY = Path(LOCK_DIRECTORY) / "wm-bench-slot-queue"
QUEUE_POLL_SECONDS = 0.05
LEGACY_CORES_PER_SLOT = 2
ACTIVE = "WM_BENCH_SLOT_ACTIVE"
SELECTOR = "WM_BENCH_SLOT"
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
    """Give each core after the first two its own slot, preserving existing slot IDs.

    Slots shrink to the CPUs in the inherited affinity mask (for example the owner's desktop
    core is excluded); a slot left with no CPU is dropped.
    """
    allowed = os.sched_getaffinity(0)
    cores = physical_cores()
    count = max(0, len(cores) // LEGACY_CORES_PER_SLOT - 1)
    first = len(cores) - count * LEGACY_CORES_PER_SLOT
    result = {}

    # Append newly available cores so running benchmarks still lock the same slots.
    for index, siblings in enumerate(cores[first:] + cores[1:first]):
        if siblings in cores[:2]:
            continue

        cpus = siblings & allowed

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
def ticket(candidates):
    """Reserve a FIFO position. The kernel drops the ticket lock on process death."""
    with lock(QUEUE_LOCK, fcntl.LOCK_EX):
        QUEUE_DIRECTORY.mkdir(exist_ok=True)
        sequence = max((int(path.name) for path in QUEUE_DIRECTORY.iterdir()), default=0) + 1
        path = QUEUE_DIRECTORY / str(sequence)
        owner = lock(path, fcntl.LOCK_EX)
        requested = " ".join(map(str, candidates))
        owner.write(f"{os.getpid()} {requested}\n")
        owner.flush()

    try:
        yield path
    finally:
        with lock(QUEUE_LOCK, fcntl.LOCK_EX):
            path.unlink()
            owner.close()


def eligible_slots(own, candidates):
    """Reap stale tickets and keep earlier requests ahead on shared slots."""
    blocked = set()

    for path in sorted(QUEUE_DIRECTORY.iterdir(), key=lambda entry: int(entry.name)):
        if path == own:
            return tuple(index for index in candidates if index not in blocked)

        if stale := lock(path, fcntl.LOCK_EX | fcntl.LOCK_NB):
            with stale:
                path.unlink()

            continue

        record = path.read_text().split()

        if not record:
            continue

        pid, *requested = record

        if not Path(f"/proc/{pid}").exists():
            path.unlink()
            continue

        if requested == ["none"]:
            continue  # Older runners can still own machine-wide tickets.

        blocked.update(map(int, requested))

    raise RuntimeError("benchmark ticket disappeared")


def try_claim(candidates):
    for index in candidates:
        # Older worktrees lock both cores exclusively. Share their group lock while
        # independently locking one core so old and new runners can safely coexist.
        legacy_path = SLOT_LOCK.format(index // LEGACY_CORES_PER_SLOT)
        group = lock(legacy_path, fcntl.LOCK_SH | fcntl.LOCK_NB)

        if group is None:
            continue

        if slot := lock(PAIR_LOCK.format(index), fcntl.LOCK_EX | fcntl.LOCK_NB):
            held.extend((group, slot))
            return index

        group.close()

    return None


def claim_queued(candidates):
    start = time.monotonic()
    announced = False

    with ticket(candidates) as own:
        while True:
            with lock(QUEUE_LOCK, fcntl.LOCK_EX):
                eligible = eligible_slots(own, candidates)

                if (index := try_claim(eligible)) is not None:
                    return index, time.monotonic() - start

            if not announced:
                print(f"bench pid {os.getpid()} queued for slot", file=sys.stderr, flush=True)
                announced = True

            time.sleep(QUEUE_POLL_SECONDS)


def claim():
    """Claim a slot and pin to it. Call after builds, before wm starts.

    Idempotent: a bench started by another bench inherits the parent's claim.
    """
    if os.environ.get(ACTIVE) not in (None, "", "none"):
        return

    selector = os.environ.get(SELECTOR, "")
    available = slots()

    if selector:
        try:
            choice = int(selector)
        except ValueError:
            raise SystemExit(
                f"invalid benchmark slot {selector!r}; use a numeric slot or unset WM_BENCH_SLOT"
            ) from None

        if choice not in available:
            raise SystemExit(f"bench slot {choice} unavailable in current CPU affinity")

        candidates = (choice,)
    else:
        candidates = tuple(available)

    if not candidates:
        raise SystemExit("no CPU slots in current affinity; use sandbox --bench on the host")

    index, elapsed = claim_queued(candidates)
    os.environ[ACTIVE] = str(index)

    os.sched_setaffinity(0, available[index])
    cpus = format_cpu_list(available[index])
    print(f"bench slot {index}: cpus {cpus}, waited {elapsed:.3f}s", file=sys.stderr, flush=True)
