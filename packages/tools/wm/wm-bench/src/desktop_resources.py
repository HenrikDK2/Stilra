"""Desktop resource windows and existing focus and startup measurements."""

import subprocess as sp
import time

import bench_session as bench
from bench_session import CLOCK, WARMUP, receive, session
from desktop_core import events, frames, hdr_scenario, scenario

IDLE_WINDOW_SECONDS = 1
MAX_RESOURCE_SAMPLES = 5
ACTIVE_FRAMES = 120
ACTIVE_TIMEOUT_SECONDS = 60
NS_PER_SECOND = 1e9


@scenario
def focus(n):
    with session(trace=True) as s:
        left = s.surface()
        right = s.surface()
        receive(left, "leave")
        starts = []

        for index in s.trials(n):
            client, key = (right, "Super+Left") if index % 2 else (left, "Super+Right")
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
        s.mark("measured")

        for _ in range(min(n, MAX_RESOURCE_SAMPLES)):
            counters = bench.window({"wm": [s.wm.pid]}, lambda: time.sleep(IDLE_WINDOW_SECONDS))
            row = counters["groups"]["wm"]
            wakeups.append(row["voluntary"] * NS_PER_SECOND / counters["elapsed_ns"])
            pss.append(row["pss_kib"])

        s.finish()

    return {"Idle wakeups": wakeups, "PSS": pss}


@scenario
def active_cpu(n, hdr=False):
    """Compositor CPU ns per second while a client commits at 120 Hz."""
    samples = []

    with session(hdr=hdr) as s:
        for _ in range(min(n, MAX_RESOURCE_SAMPLES)):
            client = s.process(
                [s.bench, "surface", "gated", str(ACTIVE_FRAMES)], stdin=sp.PIPE, stdout=sp.PIPE
            )
            receive(client, "enter")
            s.mark("measured")
            before = bench.cpu_time(s.wm.pid)
            start = CLOCK()
            client.stdin.write(b"start\n")
            receive(client, f"{ACTIVE_FRAMES} frames", timeout=ACTIVE_TIMEOUT_SECONDS)
            elapsed = CLOCK() - start
            s.mark("teardown")
            used = bench.cpu_time(s.wm.pid) - before
            samples.append(used * NS_PER_SECOND / elapsed)
            bench.stop(client)

        s.finish()

    return {"CPU under 120 Hz client": samples}


@hdr_scenario
def active_cpu_hdr(n):
    return active_cpu(n, hdr=True)


def layout_frames(n, cold):
    """Super+Tab latencies; cold re-renders the background content before each change."""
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

    return frames(trace, starts)


@scenario
def layout(n):
    return {
        "Layout change": layout_frames(n, cold=False),
        "Layout change (new content)": layout_frames(n, cold=True),
    }
