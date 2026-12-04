"""Process readers and statistics shared by the competitor benchmark."""

from dataclasses import dataclass
import math
from pathlib import Path
import shutil
import time

CLOCK = time.monotonic_ns
MEDIAN_AND_P99 = (0.5, 0.99)


def binary(name):
    """Resolve an executable on PATH or fail with a clear message."""
    found = shutil.which(name)

    if not found:
        raise RuntimeError(f"missing executable {name}")

    return str(Path(found).resolve())


@dataclass
class Counters:
    """Cumulative scheduler counters summed over every thread of a process."""

    cpu_ns: int
    voluntary_switches: int


def counters(pid):
    cpu_ns = 0
    voluntary_switches = 0

    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            cpu_ns += int((task / "schedstat").read_text().split()[0])
            status = (task / "status").read_text()
            voluntary_switches += int(status.split("\nvoluntary_ctxt_switches:")[1].split()[0])
        except FileNotFoundError:
            # The thread exited between listing and reading.
            pass

    return Counters(cpu_ns, voluntary_switches)


def pss(pid):
    """Proportional set size in KiB."""
    rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
    return int(rollup.split("\nPss:")[1].split()[0])


def line(process, prefix):
    """Block until the process prints a line starting with `prefix`."""
    for raw in process.stdout:
        if raw.startswith(prefix):
            return raw.strip()

    raise RuntimeError(f"client exited waiting for {prefix!r}")


def quantiles(values):
    """Nearest-rank median and p99."""
    ordered = sorted(values)
    return [ordered[math.ceil(rank * len(values)) - 1] for rank in MEDIAN_AND_P99]
