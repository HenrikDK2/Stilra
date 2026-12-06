"""Output-local workloads in a two-output headless session."""

from contextlib import contextmanager
import os
from pathlib import Path
import select
import shlex
import subprocess as sp
import time
from unittest.mock import patch

import bench_session as bench
from bench_deadline import scenario_deadline
from bench_drag import PointerClient
from desktop_core import events, frames, first_event_stamp
from session_io import dump_frame, log_lines

SECOND = "output WM-2 {\n scale = 1.5\n"


@contextmanager
def outputs(*, dump=None, **options):
    """Keep the original display mode for comparisons with older binaries."""
    config = Path(os.environ["WM_BENCH_CONFIG"])
    secondary = SECOND

    if os.environ.get("WM_MULTIMONITOR_MIXED"):
        secondary += " mode = 1920x1080@60\n"

    config.write_text(secondary + "}\n")
    launcher = config.with_suffix(".launch")
    wm = os.environ.get("WM_BENCH_WM", Path(os.environ["WM_BENCH_EXE"]).with_name("wm"))
    command = [str(wm), "--outputs", "2"]

    if dump is not None:
        command.extend(["--dump", str(dump)])

    launcher.write_text(f'#!/bin/sh\nexec {shlex.join(command)} "$@"\n')
    launcher.chmod(0o700)

    with patch.dict(os.environ, {"WM_BENCH_WM": str(launcher)}):
        with bench.session(wallpaper=False, **options) as session:
            yield session, config, secondary


def commits(session):
    client = session.process(
        [session.bench, "surface", "commits"],
        env=dict(session.env, WM_BENCH_DAMAGE="line", WM_BENCH_CONTENT="terminal"),
        stdout=sp.PIPE,
    )
    return client


def next_commit(client):
    while True:
        line = bench.receive(client)

        if line.startswith("commit "):
            return int(line.split()[1])


def gaps(session, clients, count):
    previous = [next_commit(client) for client in clients]
    samples = [[] for _ in clients]
    pipes = {client.stdout: slot for slot, client in enumerate(clients)}
    seen = [0 for _ in clients]
    measuring = False

    while any(len(row) < count for row in samples):
        oldest = min(stamp for stamp, row in zip(previous, samples) if len(row) < count)
        remaining = max(0, bench.TIMEOUT - (bench.CLOCK() - oldest) / 1e9)
        readable, _, _ = select.select(pipes, [], [], remaining)

        if not readable or not remaining:
            raise TimeoutError("waiting for output cadence")

        for pipe in readable:
            slot = pipes[pipe]
            stamp = next_commit(clients[slot])

            if measuring and len(samples[slot]) < count:
                samples[slot].append(stamp - previous[slot])

            previous[slot] = stamp
            seen[slot] += 1

        if not measuring and min(seen) >= bench.WARMUP:
            if observe := bench.resource_observer.get():
                observe(session.wm.pid, "start")

            measuring = True

    return samples


def cadence(count):
    with outputs() as (session, _, _):
        primary = commits(session)
        next_commit(primary)
        session.send("Super+2")
        secondary = commits(session)
        first, second = gaps(session, [primary, secondary], count)
        session.finish()

    return {"Mixed cadence WM-1": first, "Mixed cadence WM-2": second}


def single_busy(count):
    with outputs() as (session, _, _):
        (samples,) = gaps(session, [commits(session)], count)
        session.finish()

    return {"WM-1 cadence with WM-2 idle": samples}


def drag(count):
    with outputs(trace=count + bench.WARMUP) as (session, _, _):
        width, height = map(int, bench.SIZE.split("x"))
        window = session.process([session.bench, "surface", "ready-keys"], stdout=sp.PIPE)
        bench.receive(window, "shown")
        session.send("Super+t")
        mixed = os.environ.get("WM_MULTIMONITOR_MIXED")
        second_width, second_height = (1920, 1080) if mixed else (width, height)
        session.env["WM_BENCH_SIZE"] = f"{width + round(second_width / 1.5)}x{height}"
        pointer = PointerClient(session)
        y = min(height, round(second_height / 1.5)) // 2
        pointer.command(f"drag left {width // 2} {height // 2}")
        starts = []

        for index in session.trials(count):
            # Pace the input source at 60 Hz so every motion can produce a frame.
            time.sleep(1 / 60)
            x = width + (120 if index % 2 else -120)
            starts.append(pointer.command(f"move {x} {y}"))

        time.sleep(1 / 60)
        end = pointer.command("button left up")
        samples = frames(list(events(session)), starts, end)

    return {"Cross-output drag motion/frame": samples}


def replug(count):
    dump = Path(os.environ["WM_BENCH_CONFIG"]).with_suffix(".ppm")

    with outputs(trace=count + bench.WARMUP, dump=dump) as (session, config, secondary):
        logfile = Path(session.env["XDG_STATE_HOME"]) / "stilra/logs/wm.log"
        lines = log_lines(logfile, session.stack)
        pidfd = os.pidfd_open(session.wm.pid)
        session.stack.callback(os.close, pidfd)
        starts = []

        for index in session.trials(count):
            reload(config, secondary + " enabled = no\n}\n", lines, pidfd, dump)
            start = bench.CLOCK()
            reload(config, secondary + "}\n", lines, pidfd, dump)

            if index >= bench.WARMUP:
                starts.append(start)

        trace = list(events(session))

    samples = []

    for start, end in zip(starts, starts[1:] + [trace[-1][0] + 1]):
        added = first_event_stamp(trace, "output-added", start, end)
        samples.append(first_event_stamp(trace, "frame", added, end) - start)

    return {"Output replug/first frame": samples}


def reload(config, source, lines, pidfd, dump):
    edited = config.with_suffix(".edit")
    edited.write_text(source)

    with scenario_deadline(10, label="output reload and frame"):
        edited.replace(config)

        for line in lines:
            if b"configuration reload finished" in line:
                assert b'result="ok"' in line
                break

        dump_frame(pidfd, dump)


WORKLOADS = (cadence, single_busy, drag, replug)
SCENARIOS = sorted(scenario.__name__ for scenario in WORKLOADS)


def workloads(only):
    for scenario in WORKLOADS:
        if not only or scenario.__name__ in only:
            yield scenario, "off", "multimonitor"
