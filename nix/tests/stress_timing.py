"""Record orchestration durations and validate revision-owned command measurements."""

import json
import math
import time
from contextlib import contextmanager


@contextmanager
def phase(directory, name, reference=None):
    started, success = time.monotonic(), False
    try:
        yield
        success = True
    finally:
        row = {
            "schema_version": 1,
            "clock": "monotonic-duration",
            "phase": name,
            "reference": reference,
            "seconds": time.monotonic() - started,
            "success": success,
        }
        text = json.dumps(row)
        print(f"stress-vm-timing: {text}", flush=True)
        try:
            directory.mkdir(parents=True, exist_ok=True)
            with (directory / "vm-timings.jsonl").open("a") as output:
                output.write(text + "\n")
        except OSError as error:
            print(f"stress-vm: cannot record {name} timing: {error}", flush=True)


def nonnegative(value):
    assert type(value) in {int, float} and math.isfinite(value) and value >= 0, value


def runner_phases(directory, runs):
    path = directory.with_suffix(".timings.jsonl")
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    expected = [("prepare", None)]
    for index in range(1, runs + 1):
        expected.extend((name, index) for name in ("invoke", "verify-source", "collect"))
    expected.extend((name, None) for name in ("archive", "cleanup"))
    assert [(row["phase"], row["run_index"]) for row in rows] == expected, rows
    for row in rows:
        assert row["schema_version"] == 1 and row["clock"] == "monotonic-duration", row
        assert row["manifest"] == f"{directory.name}/manifest.json", row
        assert row["success"] is True, row
        nonnegative(row["seconds"])


def command_phases(directory, required):
    path = directory / "logs/command-metrics.jsonl"
    if not path.is_file():
        assert not required, path
        print("stress-vm: selected revision has no command phase metrics", flush=True)
        return []
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    expected = ["stress-release-build", "stress-tool-build", "bench-stress"]
    observed = [row["phase"] for row in rows]
    if required:
        assert observed == expected, rows
    else:
        missing = [name for name in expected if name not in observed]
        if missing:
            print(f"stress-vm: selected revision lacks command phases: {missing}", flush=True)
    for row in rows:
        assert row["schema_version"] == 1, row
        if required:
            assert row["exit_code"] == 0, row
        for key in (
            "wall_seconds",
            "child_user_seconds",
            "child_system_seconds",
            "child_peak_rss_kib",
        ):
            nonnegative(row[key])
        assert type(row["available_cpus"]) is int and row["available_cpus"] > 0, row
        print(f"stress-vm: {row['phase']} {row['wall_seconds']:.3f}s", flush=True)
    return [path, directory / "logs/timings.tsv"]
