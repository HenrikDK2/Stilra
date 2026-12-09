"""Journey metric channel and repeat summaries.

The host hands every worker a private directory through `--metrics=<name>`. A case calls
`record(name, value)`; the worker keeps the numbers in `metrics.json` there, and the host reads
it after the run, prints it and keeps `journey-metrics/latest.json` beside the build output.
`--repeat N` runs each job N times and reports pass/fail counts and metric variance. Workers
seed `random` from `--seed=N` (default 1), so repeats differ only by timing, never by draws.
"""

import json
import os
import random
import statistics
import sys
from collections import defaultdict
from pathlib import Path

DIRECTORY = "JOURNEY_METRICS_DIR"
DEFAULT_SEED = 1


def configure(binaries, case, options):
    """Worker side: point `record` at this run's directory and seed `random`."""
    seed = DEFAULT_SEED

    for option in options:
        if option.startswith("--metrics="):
            directory = (
                Path(binaries).parent / "journey-metrics" / option.removeprefix("--metrics=")
            )
            directory.mkdir(parents=True, exist_ok=True)
            os.environ[DIRECTORY] = str(directory)
        elif option.startswith("--seed="):
            seed = int(option.removeprefix("--seed="))

    random.seed(seed)


def record(**values):
    """Case side: keep numeric `values` in this run's `metrics.json`; a no-op outside a harness."""
    if not (directory := os.environ.get(DIRECTORY)):
        return

    path = Path(directory) / "metrics.json"

    try:
        merged = json.loads(path.read_text())
    except (OSError, ValueError):
        merged = {}

    merged.update(values)
    path.write_text(json.dumps(merged, sort_keys=True))


class Request:
    """The host side of `--repeat N`, `--seed N` and the metric directories."""

    def __init__(self, binaries, repeat, seed):
        self.root = Path(binaries).parent / "journey-metrics"
        self.token = f"run-{os.getpid()}"
        self.repeat = repeat
        self.seed = seed
        self.runs = defaultdict(list)

    def options(self, run):
        return [f"--metrics={self.token}/{run}", f"--seed={self.seed}"]

    def finish(self, key, run, status):
        path = self.root / self.token / str(run) / "metrics.json"

        try:
            values = json.loads(path.read_text())
        except (OSError, ValueError):
            values = {}

        self.runs[key].append((status, values))

    def summary(self):
        rows = {}

        for key, runs in sorted(self.runs.items()):
            names = sorted({name for _, values in runs for name in values})
            rows[key] = {
                "runs": len(runs),
                "passed": sum(1 for status, _ in runs if not status),
                "metrics": {
                    name: spread([values[name] for _, values in runs if name in values])
                    for name in names
                },
            }

        return rows

    def report(self):
        rows = self.summary()

        if not rows or (self.repeat == 1 and not any(row["metrics"] for row in rows.values())):
            return

        self.root.mkdir(exist_ok=True)
        (self.root / "latest.json").write_text(json.dumps(rows, indent=1, sort_keys=True))

        for key, row in rows.items():
            if self.repeat > 1:
                print(f"repeat {key}: {row['passed']}/{row['runs']} passed", flush=True)

            for name, stats in row["metrics"].items():
                print(
                    f"  {key} {name} mean {stats['mean']:.4g} sd {stats['stdev']:.3g} "
                    f"min {stats['min']:.4g} max {stats['max']:.4g} n {stats['n']}",
                    flush=True,
                )

        print(f"metrics: {self.root / 'latest.json'}", flush=True)


def spread(values):
    values = [value for value in values if isinstance(value, int | float)]

    return {
        "n": len(values),
        "mean": statistics.fmean(values),
        "stdev": statistics.stdev(values) if len(values) > 1 else 0.0,
        "min": min(values),
        "max": max(values),
    }


def request(arguments, binaries):
    """Split `--repeat N` and `--seed N` from the case list."""
    arguments = list(arguments)
    values = {}

    for flag, default in (("--repeat", 1), ("--seed", DEFAULT_SEED)):
        if flag in arguments:
            at = arguments.index(flag)

            if at + 1 >= len(arguments) or not arguments[at + 1].isdigit():
                sys.exit(f"{flag} needs a number")

            values[flag] = int(arguments.pop(at + 1))
            arguments.pop(at)

    repeat = values.get("--repeat", 1)

    if repeat < 1:
        sys.exit("--repeat needs at least 1")

    return arguments, Request(binaries, repeat, values.get("--seed", DEFAULT_SEED))
