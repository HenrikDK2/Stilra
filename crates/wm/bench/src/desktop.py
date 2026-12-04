"""Private headless workloads for the desktop cost ranking."""
import os
from pathlib import Path
import subprocess as sp
import tempfile

import bench_session as bench
from bench_session import CLOCK, WARMUP, receive, session, stats

SCENARIOS = []
EFFECTS = "window {\n opacity = 80%\n blur = 20\n}\n"


def scenario(fn):
    SCENARIOS.append(fn)
    return fn


def events(s):
    s.finish()
    for line in (s.path / "trace").read_text().splitlines():
        stamp, name, arg = line.split()
        yield int(stamp), name, arg


def measure(binary, quick):
    os.environ["WM_BENCH_EXE"] = str(binary)
    os.environ["WM_BENCH_COMPOSE"] = "1"
    result = []
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "config"
        os.environ["WM_BENCH_CONFIG"] = str(path)
        for size in ("1920x1080", "5120x1440"):
            bench.SIZE = size
            for effects in ("off", "on"):
                for fn in SCENARIOS:
                    for run in range(1, 4):
                        path.write_text(EFFECTS if effects == "on" else "")
                        values = fn(8 if quick else 100)
                        for operation, samples in values.items():
                            if not samples or min(samples) < 0:
                                raise ValueError(f"invalid samples: {operation}")
                            result.append(dict(operation=operation, size=size, effects=effects,
                                               run=run, **stats(samples)))
    return result


@scenario
def keys(n):
    with session() as s:
        client = s.process([s.bench, "surface", "keys"], stdout=sp.PIPE)
        receive(client, "enter")
        samples = []
        for _ in range(n + WARMUP):
            sent = s.send("a")
            event, timestamp = receive(client).split()
            if event != "key":
                raise ValueError(event)
            samples.append(int(timestamp) - sent)
        s.finish()
    return {"Key press": samples[WARMUP:]}
