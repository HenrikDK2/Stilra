"""Desktop resource windows and existing focus and startup measurements."""
import subprocess as sp
import time
from pathlib import Path

import bench_session as bench
from bench_session import CLOCK, WARMUP, receive, session
from desktop import events, frames, scenario


@scenario
def focus(n):
    with session(trace=True) as s:
        left = s.surface()
        right = s.surface()
        receive(left, "leave")
        starts = []
        for i in range(n + WARMUP):
            client, key = (right, "Super+Left") if i % 2 else (left, "Super+Right")
            starts.append(s.send(key))
            receive(client, "enter")
        trace = list(events(s))
    return {"Focus change": frames(trace, starts)}


@scenario
def startup(n):
    samples = []
    for _ in range(n):
        with session() as s:
            samples.append(s.startup_ns)
            s.finish()
    return {"Startup": samples}


@scenario
def idle(n):
    wakeups, pss = [], []
    with session() as s:
        s.surface()
        for _ in range(min(n, 5)):
            counters = bench.window({"wm": [s.wm.pid]}, lambda: time.sleep(1))
            row = counters["groups"]["wm"]
            wakeups.append(row["voluntary"] * 1e9 / counters["elapsed_ns"])
            pss.append(row["pss_kib"])
        s.finish()
    return {"Idle wakeups": wakeups, "PSS": pss}


@scenario
def active_cpu(n):
    samples = []
    with session() as s:
        sched = Path(f"/proc/{s.wm.pid}/schedstat")
        for _ in range(min(n, 5)):
            client = s.process([s.bench, "surface", "gated", "120"], stdin=sp.PIPE, stdout=sp.PIPE)
            receive(client, "enter")
            before = int(sched.read_text().split()[0])
            start = CLOCK()
            client.stdin.write(b"start\n")
            receive(client, "120 frames", timeout=60)
            elapsed = CLOCK() - start
            used = int(sched.read_text().split()[0]) - before
            samples.append(used * 1e9 / elapsed)
            bench.stop(client)
        s.finish()
    return {"CPU under 120 Hz client": samples}
