"""Compare matched profile reports with a distinct invalid-evidence result."""

import json
from collections import defaultdict

from .contract import complete
from .phases import metrics


def frame_metrics(frames, begin, end):
    outputs = defaultdict(list)

    for frame in frames:
        if begin <= frame["frame_ns"] < end:
            outputs[frame["output"]].append(frame)

    return {output: metrics(rows) for output, rows in outputs.items()}


def load(directory, name):
    with (directory / name).open() as stream:
        return json.load(stream)


def capture_pairs(baseline, candidate):
    paths = baseline, candidate
    scenarios = [(path / "scenario.json").is_file() for path in paths]

    if not any(scenarios):
        return [(None, None, *(load(path, "report.json") for path in paths))]

    if not all(scenarios):
        raise ValueError("both captures must use the same capture mode")

    before, after = (load(path, "scenario.json") for path in paths)

    if not isinstance(before, dict) or before != after or not before.get("workload"):
        raise ValueError("scenario phases and workload labels must match")

    return [
        (phase, before["workload"], *(load(path / str(index), "report.json") for path in paths))
        for index, phase in enumerate(before["phases"], 1)
    ]


def incompatibilities(before, after, phase_workload):
    old, new = before["capture"], after["capture"]

    for key in ("schema_version", "clock_domain", "boot_id", "os_release", "mode", "deep_perf"):
        if old.get(key) is None or old.get(key) != new.get(key):
            yield f"incompatible {key}"

    if phase_workload is None and (
        not old.get("workload") or old["workload"] != new.get("workload")
    ):
        yield "matching workload labels required"

    old_duration, new_duration = old["duration_ns"], new["duration_ns"]

    if abs(old_duration - new_duration) > max(100_000_000, old_duration // 10):
        yield "capture window durations differ"

    for key in ("renderer", "gpu", "outputs", "config_sha256"):
        previous, current = before["session"].get(key), after["session"].get(key)

        if previous != current or (key != "gpu" and not previous):
            yield f"incompatible session {key}"

    for label, result in (("baseline", before), ("candidate", after)):
        evidence = result.get("coverage", {}).get("frames", {})

        if not complete(evidence):
            yield f"{label} frame evidence incomplete: {evidence.get('reason', 'coverage missing')}"


def rows(before, after, minimum, limit):
    old_outputs = before["comparison_outputs"]
    new_outputs = after["comparison_outputs"]

    for output in sorted(old_outputs.keys() | new_outputs.keys()):
        old = old_outputs.get(output, {})
        new = new_outputs.get(output, {})
        old_timing, new_timing = old.get("timing") or {}, new.get("timing") or {}

        if any(timing.get("samples", 0) < minimum for timing in (old_timing, new_timing)):
            yield {"output": output, "invalid": f"each capture needs {minimum} timed frames"}
            continue

        old_p99, new_p99 = old_timing["p99"], new_timing["p99"]

        if old_p99 <= 0 or new_p99 <= 0:
            yield {"output": output, "invalid": "frame p99 must be positive"}
            continue

        percent = 100 * (new_p99 - old_p99) / old_p99
        yield {
            "output": output,
            "baseline": {"p99_ns": old_p99, "frames": old["frames"], "misses": old["misses"]},
            "candidate": {"p99_ns": new_p99, "frames": new["frames"], "misses": new["misses"]},
            "delta_percent": percent,
            "regression": percent > limit,
        }


def compare(baseline, candidate, minimum, limit):
    comparisons = []
    reasons = []

    try:
        for phase, workload, before, after in capture_pairs(baseline, candidate):
            errors = list(incompatibilities(before, after, workload))
            label = f"{phase}: " if phase else ""

            if errors:
                reasons.extend(label + error for error in errors)
                continue

            for row in rows(before, after, minimum, limit):
                if "invalid" in row:
                    reasons.append(f"{label}{row['output']}: {row['invalid']}")
                else:
                    comparisons.append({"phase": phase, **row})
    except (OSError, ValueError, TypeError, KeyError) as error:
        reasons.append(str(error))

    if not comparisons and not reasons:
        reasons.append("no timed frames in either capture")

    status = (
        "invalid"
        if reasons
        else "regression"
        if any(row["regression"] for row in comparisons)
        else "pass"
    )

    return {
        "schema_version": 1,
        "status": status,
        "limit_percent": limit,
        "min_frames": minimum,
        "rows": comparisons,
        "reasons": reasons,
    }
