"""Client commit-to-frame workloads, including HDR output."""

import os
import subprocess as sp
from pathlib import Path

import bench_session as bench
from bench_session import WARMUP, receive, session
from desktop_core import events, frames, hdr_scenario, scenario


def commit_frames(n, hdr=False, pq=False, measure_cpu=False):
    """Commit-to-frame latencies and, when asked, compositor CPU ns per commit."""
    with session(trace=n + WARMUP, hdr=hdr) as s:
        if pq:
            default_helper = s.bench.parent / "examples/flow-client"
            helper = os.environ.get("WM_BENCH_FLOW_CLIENT", default_helper)
            command = [helper, "color-patch-bench"]
        else:
            command = [s.bench, "surface", "commits"]

        client = s.process(command, stdout=sp.PIPE)
        starts = []

        while len(starts) < n + WARMUP + 1:
            line = receive(client)

            if line.startswith("commit "):
                starts.append(int(line.split()[1]))

                if measure_cpu and len(starts) == WARMUP + 1:
                    before = bench.cpu_time(s.wm.pid)

        cpu = (bench.cpu_time(s.wm.pid) - before) / n if measure_cpu else None
        trace = list(events(s))

    return frames(trace, starts[:-1], end=starts[-1]), cpu


@scenario
def client_frames(n):
    return {"Client commit/frame": commit_frames(n)[0]}


@scenario
def client_frames_scaled(n):
    """Scale-1 client on a 1.5 output: every commit is resampled to physical size."""
    config = Path(os.environ["WM_BENCH_CONFIG"])
    config.write_text(config.read_text() + "output {\n scale = 1.5\n}\n")

    return {"Client commit/frame (scale 1.5)": commit_frames(n)[0]}


@hdr_scenario
def client_frames_hdr_sdr(n):
    return {"Client commit/frame": commit_frames(n, hdr=True)[0]}


@hdr_scenario
def client_frames_hdr_pq(n):
    return {"Client commit/frame (PQ)": commit_frames(n, hdr=True, pq=True)[0]}
