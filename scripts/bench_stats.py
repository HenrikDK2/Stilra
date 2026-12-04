"""Procfs readers and sample statistics shared by the script benchmarks."""

from dataclasses import dataclass
from pathlib import Path
import time

CLOCK = time.monotonic_ns
PROC_STAT_UTIME_INDEX = 11  # Fields after the closing ")" of /proc/<pid>/stat.
PROC_STAT_STIME_INDEX = 12


def stats(values):
    """Nearest-rank summary of samples; None fields when empty.

    >>> stats([5, 1, 3])["p50"]
    3
    """
    ordered = sorted(values)

    def rank(percentile):
        if not ordered:
            return None

        return ordered[(len(ordered) * percentile + 99) // 100 - 1]

    return dict(
        n=len(ordered),
        min=ordered[0] if ordered else None,
        p50=rank(50),
        p95=rank(95),
        p99=rank(99),
        max=ordered[-1] if ordered else None,
    )


def quantiles(values):
    """Nearest-rank [median, p99]."""
    summary = stats(values)

    return [summary["p50"], summary["p99"]]


def fields(path):
    """Integer `key: value [unit]` lines of a procfs file."""
    pairs = (line.split(":", 1) for line in Path(path).read_text().splitlines() if ":" in line)

    return {
        key: int(value.split()[0])
        for key, value in pairs
        if value.strip() and value.split()[0].isdigit()
    }


@dataclass
class Counters:
    """Cumulative scheduler counters summed over every thread of a process."""

    cpu_ns: int
    voluntary_switches: int
    involuntary_switches: int


def counters(pid):
    """Scheduler runtime and context switches of all threads of `pid`."""
    total = Counters(0, 0, 0)

    for task in (Path("/proc") / str(pid) / "task").iterdir():
        try:
            status = fields(task / "status")
            total.cpu_ns += int((task / "schedstat").read_text().split()[0])
        except FileNotFoundError:
            # The thread exited between listing and reading.
            continue

        total.voluntary_switches += status["voluntary_ctxt_switches"]
        total.involuntary_switches += status["nonvoluntary_ctxt_switches"]

    return total


def cpu_time(pid):
    """Total scheduler runtime of the threads of `pid`, in nanoseconds."""
    return counters(pid).cpu_ns


def pss(pid):
    """Proportional set size in KiB."""
    return fields(Path("/proc") / str(pid) / "smaps_rollup")["Pss"]


def peak_rss_kib(pid):
    """Peak resident set size (VmHWM) in KiB."""
    return fields(Path("/proc") / str(pid) / "status")["VmHWM"]


def fdinfo_lines(pid, prefixes):
    """Sorted distinct fdinfo lines of `pid` that start with one of `prefixes`."""
    lines = set()

    for descriptor in (Path("/proc") / str(pid) / "fdinfo").iterdir():
        for text in descriptor.read_text().splitlines():
            if text.startswith(tuple(prefixes)):
                lines.add(text)

    return sorted(lines)


def sample(pid):
    """CPU ticks, memory, context switches and I/O counters of one process."""
    proc = Path("/proc") / str(pid)
    stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = fields(proc / "smaps_rollup")

    try:
        io = fields(proc / "io")
    except OSError:
        io = {}

    switches = counters(pid)

    return dict(
        cpu_ticks=int(stat[PROC_STAT_UTIME_INDEX]) + int(stat[PROC_STAT_STIME_INDEX]),
        rss_kib=memory["Rss"],
        pss_kib=memory["Pss"],
        voluntary=switches.voluntary_switches,
        involuntary=switches.involuntary_switches,
        read_bytes=io.get("read_bytes"),
        write_bytes=io.get("write_bytes"),
    )


def descendants(pid):
    """Yield every transitive child pid of `pid`."""
    for task in (Path("/proc") / str(pid) / "task").iterdir():
        for child in map(int, (task / "children").read_text().split()):
            yield child
            yield from descendants(child)
