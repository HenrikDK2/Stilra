"""Desktop resource windows and existing focus and startup measurements."""

import subprocess as sp
import time

import bench_session as bench
from bench_session import CLOCK, WARMUP, receive, session
from desktop import events, frames, hdr_scenario, scenario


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
def active_cpu(n, hdr=False):
    samples = []
    with session(hdr=hdr) as s:
        for _ in range(min(n, 5)):
            client = s.process([s.bench, "surface", "gated", "120"], stdin=sp.PIPE, stdout=sp.PIPE)
            receive(client, "enter")
            before = bench.cpu_time(s.wm.pid)
            start = CLOCK()
            client.stdin.write(b"start\n")
            receive(client, "120 frames", timeout=60)
            elapsed = CLOCK() - start
            used = bench.cpu_time(s.wm.pid) - before
            samples.append(used * 1e9 / elapsed)
            bench.stop(client)
        s.finish()
    return {"CPU under 120 Hz client": samples}


@hdr_scenario
def active_cpu_hdr(n):
    return active_cpu(n, hdr=True)


@scenario
def layout(n):
    samples = {}
    for cold in (False, True):
        with session(trace=True) as s:
            env = dict(s.env)
            env.setdefault("WM_BENCH_CONTENT", "terminal")
            env.setdefault("WM_BENCH_DAMAGE", "line")
            background = s.process(
                [s.bench, "surface", "step"],
                stdin=sp.PIPE,
                stdout=sp.PIPE,
                env=env,
            )
            receive(background, "shown")
            s.surface(content="browser")
            starts = []
            for _ in range(n + WARMUP):
                if cold:
                    background.stdin.write(b"next\n")
                    receive(background, "shown")
                key = s.process([s.bench, "key", "Super+Tab"], stdout=sp.PIPE)
                starts.append(int(receive(key)))
                if key.wait(timeout=bench.TIMEOUT):
                    raise RuntimeError("layout injection failed")
            trace = list(events(s))
        samples["Layout change (new content)" if cold else "Layout change"] = frames(trace, starts)
    return samples
