"""Procfs counters and wall timing for private compositor sessions."""

from pathlib import Path
import sys
import time

CLOCK = time.monotonic_ns
PROC_STAT_UTIME_INDEX = 11  # Fields after the closing ")" of /proc/<pid>/stat.
PROC_STAT_STIME_INDEX = 12
WINDOW_SNAPSHOT_KEYS = ("rss_kib", "pss_kib")  # Endpoint values, not deltas.


class PhaseTimes:
    """Track benchmark wall phases without logging during a sample."""

    def __init__(self):
        self.started = CLOCK()
        self.previous = None
        self.totals = {}

    def mark(self, name):
        now = CLOCK()

        if self.previous is not None:
            self.totals[self.previous] = self.totals.get(self.previous, 0) + now - self.started

        self.started = now
        self.previous = name

    def report(self):
        self.mark(None)
        fields = " ".join(f"{name}={ns / 1e9:.6f}s" for name, ns in self.totals.items())
        print(f"bench phases: {fields}", file=sys.stderr, flush=True)


def cpu_time(pid):
    """Total scheduler runtime of the compositor threads, in nanoseconds."""
    schedstats = Path(f"/proc/{pid}/task").glob("*/schedstat")
    return sum(int(stat.read_text().split()[0]) for stat in schedstats)


def fields(path):
    """Integer `key: value [unit]` lines of a procfs file."""
    pairs = (line.split(":", 1) for line in path.read_text().splitlines() if ":" in line)
    return {
        key: int(value.split()[0])
        for key, value in pairs
        if value.strip() and value.split()[0].isdigit()
    }


def sample(pid):
    """CPU ticks, memory, context switches and I/O counters of one process."""
    proc = Path("/proc") / str(pid)
    stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = fields(proc / "smaps_rollup")

    try:
        io = fields(proc / "io")
    except OSError:
        io = {}

    switches = [fields(task / "status") for task in (proc / "task").iterdir()]

    return dict(
        cpu_ticks=int(stat[PROC_STAT_UTIME_INDEX]) + int(stat[PROC_STAT_STIME_INDEX]),
        rss_kib=memory["Rss"],
        pss_kib=memory["Pss"],
        voluntary=sum(s["voluntary_ctxt_switches"] for s in switches),
        involuntary=sum(s["nonvoluntary_ctxt_switches"] for s in switches),
        read_bytes=io.get("read_bytes"),
        write_bytes=io.get("write_bytes"),
    )


def descendants(pid):
    """Yield every transitive child pid of `pid`."""
    for task in (Path("/proc") / str(pid) / "task").iterdir():
        for child in map(int, (task / "children").read_text().split()):
            yield child
            yield from descendants(child)


def sum_counters(rows):
    """Sum each counter over process rows; None when any process lacks it."""
    return {
        key: sum(row[key] for row in rows) if all(row[key] is not None for row in rows) else None
        for key in rows[0]
    }


def snapshot(groups):
    """Counters per named group of pids."""
    return {name: sum_counters([sample(pid) for pid in pids]) for name, pids in groups.items()}


def window(groups, wait):
    """Counter deltas over `wait()`; memory fields are the end-of-window values."""
    before = snapshot(groups)
    start = CLOCK()
    wait()
    after = snapshot(groups)

    for name, row in after.items():
        for key in row:
            if key in WINDOW_SNAPSHOT_KEYS:
                continue

            earlier = before[name][key]

            if None in (row[key], earlier):
                row[key] = None
            else:
                row[key] = row[key] - earlier

    return dict(elapsed_ns=CLOCK() - start, groups=after)
