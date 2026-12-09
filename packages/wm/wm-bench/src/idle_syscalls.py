"""Syscalls per wm loop turn for bench-idle, counted with `strace -c -f` on the wm.

`perf trace`/`perf stat -e raw_syscalls:*` need tracefs, which the sandbox lacks; strace's
ptrace works. strace slows the wm, so the pass is separate (never the gated CPU/wakes runs) and
the ratio uses the turns the wm completed during that same traced window. The count covers every
wm thread; the per-syscall table names the per-turn costs (`setitimer` is the stall watchdog).
"""

import os
from pathlib import Path
import re
import signal
import subprocess as sp
import time

ROW = re.compile(r"^\s*[\d.]+\s+[\d.]+\s+\d+\s+(\d+)\s+(?:\d+\s+)?([a-z_0-9]+)\s*$")


def start(pid, path):
    """Attach `strace -c -f` to `pid`; the summary lands in `path` when `stop` runs."""
    proc = sp.Popen(["strace", "-c", "-f", "-p", str(pid), "-o", str(path)], stderr=sp.DEVNULL)
    time.sleep(0.3)

    return proc


def stop(proc, path):
    """Detach and parse the summary: {syscall: calls}; the `total` row is its sum."""
    proc.send_signal(signal.SIGINT)
    proc.wait(timeout=30)
    calls = {}

    for text in Path(path).read_text().splitlines():
        if match := ROW.match(text):
            calls[match.group(2)] = calls.get(match.group(2), 0) + int(match.group(1))

    calls.pop("total", None)

    return dict(sorted(calls.items(), key=lambda item: -item[1]))


def per_cycle(calls, cycles):
    """Syscalls per client callback cycle: total and the twelve most frequent.

    Turns cannot be the denominator under strace: every ptrace stop is a voluntary context
    switch of the traced thread, so the wm's turn counter inflates ~10x. Cycles are counted by
    the client and the loop is paced by them; the caller divides by the untraced turns/cycle."""
    if not cycles:
        return None, {}

    top = {name: count / cycles for name, count in list(calls.items())[:12]}

    return sum(calls.values()) / cycles, top


def scratch(directory):
    return Path(directory) / f"strace-{os.getpid()}-{time.monotonic_ns()}.txt"
