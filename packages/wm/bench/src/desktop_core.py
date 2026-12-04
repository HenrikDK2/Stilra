"""Scenario registry, trace helpers and the measurement matrix of the desktop cost ranking."""

import os
from pathlib import Path
import tempfile
from typing import Callable, NamedTuple

import bench_session as bench
from bench_session import WARMUP, stats
from driver_latency import TraceEvent

EFFECTS = "window {\n opacity = 80%\n blur = 20\n}\n"
OUTPUT_SIZES = ("1920x1080", "5120x1440")
EFFECT_MODES = ("off", "on")
RUNS_PER_CONFIGURATION = range(1, 4)
QUICK_ITERATIONS = 8
FULL_ITERATIONS = 100


class Scenario(NamedTuple):
    """A registered workload; `hdr` workloads run only without effects."""

    run: Callable
    hdr: bool


SCENARIOS = []


def scenario(fn):
    """Register a workload that runs for every output size and effects mode."""
    SCENARIOS.append(Scenario(fn, False))
    return fn


def hdr_scenario(fn):
    """Register a workload that runs with HDR output on, effects off."""
    SCENARIOS.append(Scenario(fn, True))
    return fn


def events(s):
    """Finish the session and yield its compositor trace events."""
    s.finish()

    for line in (s.path / "trace").read_text().splitlines():
        stamp, name, arg = line.split(maxsplit=2)
        yield TraceEvent(int(stamp), name, arg)


def first_event_stamp(trace, name, low, high, include_high=False):
    """Stamp of the first `name` event in [low, high) (or [low, high] when include_high)."""
    for stamp, event, _ in trace:
        inside = low <= stamp <= high if include_high else low <= stamp < high

        if event == name and inside:
            return stamp

    raise ValueError(f"no {name} event in the span")


def frames(trace, starts, end=None):
    """Latency from each start stamp to the next frame; spans end at the next start."""
    if end is None:
        end = trace[-1][0] + 1

    samples = []

    for begin, limit in zip(starts, starts[1:] + [end]):
        samples.append(first_event_stamp(trace, "frame", begin, limit) - begin)

    return samples[WARMUP:]


def require_valid_samples(operation, samples):
    """Reject empty or negative sample sets."""
    if not samples or min(samples) < 0:
        raise ValueError(f"invalid samples: {operation}")


def measure(binary, quick, only=None):
    """Yield one summary row per operation, size, effects mode and run.

    `only` limits the run to scenarios with those function names.
    """
    os.environ["WM_BENCH_EXE"] = str(binary)
    os.environ["WM_BENCH_COMPOSE"] = "1"
    iterations = QUICK_ITERATIONS if quick else FULL_ITERATIONS

    with tempfile.TemporaryDirectory() as directory:
        config_path = Path(directory) / "config"
        os.environ["WM_BENCH_CONFIG"] = str(config_path)

        for size in OUTPUT_SIZES:
            bench.SIZE = size

            for effects in EFFECT_MODES:
                for scenario_run, hdr in SCENARIOS:
                    if hdr and effects != "off":
                        continue

                    if only and scenario_run.__name__ not in only:
                        continue

                    for run in RUNS_PER_CONFIGURATION:
                        config_path.write_text(EFFECTS if effects == "on" else "")

                        try:
                            values = scenario_run(iterations)
                        except Exception as error:
                            name = scenario_run.__name__
                            error.add_note(f"{name}, {size}, effects {effects}, run {run}")
                            raise

                        hdr_fields = {"hdr": "on"} if hdr else {}

                        for operation, samples in values.items():
                            require_valid_samples(operation, samples)
                            yield dict(
                                operation=operation,
                                size=size,
                                effects=effects,
                                run=run,
                                **hdr_fields,
                                **stats(samples),
                            )
