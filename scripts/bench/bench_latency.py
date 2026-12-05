"""Run the wm-bench resource and latency scenarios that feed the report."""

from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess as sp
import sys

FOCUS_ITERATIONS = (12, 1000)
LAUNCH_ITERATIONS = (4, 100)
DRAG_ITERATIONS = (32, 1000)
IDLE_FOCUS_REPEATS = 3
LOAD_FOCUS_REPEATS = 1
DRAG_GEOMETRIES = ("1920x1080", "5120x1440")
DRAG_SCENARIOS = ("drag", "drag-over-tile", "drag-tile-preview", "resize-visible-edge")
RANKED_DRAG = ("drag", "5120x1440")
RANKED_DRAG_REPEATS = 3
SYNTHETIC_BLANK_LAUNCH = "synthetic-blank"
DRIVER = Path(__file__).resolve().parents[2] / "packages/tools/wm/wm-bench/src/driver.py"


@dataclass
class LatencyRun:
    """One named wm-bench latency result."""

    name: str
    result: dict


class BenchRunner:
    """Run the current harness with the snapshot's native clients."""

    def __init__(self, exe, out, size):
        self.exe = exe
        self.out = out
        self.size = size

    def run(self, *args, stock=False):
        """Run one wm-bench command and return its parsed JSON output.

        `stock` drops the benchmark config so the run measures the default setup.
        """
        env = dict(
            os.environ,
            WM_BENCH_SIZE=self.size,
            WM_BENCH_EXE=str(self.exe),
            PYTHONDONTWRITEBYTECODE="1",
        )

        if stock:
            env.pop("WM_BENCH_CONFIG", None)

        data_index = len(list(self.out.iterdir()))
        path = self.out / f"data{data_index}.json"
        sp.run([sys.executable, DRIVER, *args, "--output", path], check=True, env=env)

        return json.loads(path.read_text())


def launch_label(workload):
    if workload.get("WM_BENCH_LAUNCH") == SYNTHETIC_BLANK_LAUNCH:
        return "synthetic-blank launch"

    return "terminal output launch"


def idle_and_load_runs(runner, quick, workload):
    """Focus and launch latency, first on an idle desktop and then under load."""
    mode = int(not quick)
    runs = []

    for load in (False, True):
        focus_repeats = LOAD_FOCUS_REPEATS if load else IDLE_FOCUS_REPEATS
        plan = (
            ("focus", FOCUS_ITERATIONS[mode], focus_repeats, "focus"),
            ("launch", LAUNCH_ITERATIONS[mode], 1, launch_label(workload)),
        )

        for scenario, iterations, repeats, label in plan:
            for repeat in range(repeats):
                args = ["latency", "--scenario", scenario, "--iterations", str(iterations)]

                if load:
                    args.append("--load")

                state = "load" if load else "idle"
                name = f"{label} {state} {repeat + 1}"
                runs.append(LatencyRun(name, runner.run(*args)))

    return runs


def drag_runs(runner, quick):
    """Output-sized grab scenarios, plus the ranked rows of the stock drag.

    Returns the runs and the stock drag rows for the desktop table.
    """
    iterations = DRAG_ITERATIONS[int(not quick)]
    runs = []
    stock_drag_rows = []

    for geometry in DRAG_GEOMETRIES:
        for scenario in DRAG_SCENARIOS:
            ranked = (scenario, geometry) == RANKED_DRAG
            repeats = RANKED_DRAG_REPEATS if ranked else 1

            for repeat in range(1, repeats + 1):
                result = runner.run(
                    "latency",
                    "--scenario",
                    scenario,
                    "--size",
                    geometry,
                    "--iterations",
                    str(iterations),
                    stock=scenario == "drag",
                )
                name = f"{scenario} {geometry}"

                if ranked:
                    name += f" #{repeat}"

                runs.append(LatencyRun(name, result))

                if ranked:
                    stock_drag_rows.append(
                        dict(
                            operation="Output-sized stock drag",
                            size=geometry,
                            effects="off",
                            run=repeat,
                            **result["metrics_ns"]["send_frame"],
                        )
                    )

    return runs, stock_drag_rows
