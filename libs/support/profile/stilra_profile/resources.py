"""Interval metrics from cumulative process counters."""

from collections import defaultdict
from itertools import pairwise


def identity(process):
    return process["pid"], process["started"]


def delta(before, after):
    return after - before if before is not None and after is not None and after >= before else None


def optional_sum(values):
    observed = [value for value in values if value is not None]
    return sum(observed) if observed else None


def interval(before, after, duration, ticks):
    threads = {(row["tid"], row["started"]): row for row in before["threads"]}
    pairs = [
        (previous, row)
        for row in after["threads"]
        if (previous := threads.get((row["tid"], row["started"]))) is not None
    ]
    switches = {
        key: optional_sum(delta(previous[key], row[key]) for previous, row in pairs)
        for key in ("voluntary", "involuntary", "runqueue_ns")
    }
    engines = before["gpu_engine_ns"]
    gpu_ns = optional_sum(
        delta(engines.get(engine), now) for engine, now in after["gpu_engine_ns"].items()
    )
    cpu_ticks = delta(before["utime"] + before["stime"], after["utime"] + after["stime"])

    return {
        "seconds": duration,
        "cpu_seconds": cpu_ticks / ticks if cpu_ticks is not None else None,
        "gpu_ns": gpu_ns,
        **switches,
    }


def intervals(samples, ticks):
    for before, after in pairwise(samples):
        processes = {identity(process): process for process in before["processes"]}
        seconds = (after["mono_ns"] - before["mono_ns"]) / 1e9

        if seconds <= 0:
            continue

        yield (
            before["mono_ns"],
            after["mono_ns"],
            [
                (process, interval(previous, process, seconds, ticks))
                for process in after["processes"]
                if (previous := processes.get(identity(process))) is not None
            ],
        )


def spans_idle(frames, begin, end):
    # Background work can still run between frames.
    markers = [row["presented_ns"] for row in frames if row.get("presented_ns")]
    basis = "presentation"

    if not markers:
        markers = [row["frame_ns"] for row in frames if row.get("frame_ns")]
        basis = "frame generation" if markers else None

    if basis is None:
        return basis, []

    return basis, [
        {"start_ns": left, "end_ns": right}
        for left, right in pairwise(
            [begin, *sorted(stamp for stamp in markers if begin < stamp < end), end]
        )
        if right - left >= 2_000_000_000
    ]


def rate(rows, field, multiplier=1):
    observed = [row for row in rows if row[field] is not None]
    seconds = sum(row["seconds"] for row in observed)

    return multiplier * sum(row[field] for row in observed) / seconds if seconds else None


def gpu_memory_regions(process):
    # Prefer resident over allocated for a device and region when both exist.
    totals = {}
    resident = {}

    for identity_key, size in process.get("gpu_memory_bytes", {}).items():
        device, client, key = identity_key.split("/", 2)

        for prefix, destination in (
            ("drm-memory-", totals),
            ("drm-total-", totals),
            ("drm-resident-", resident),
        ):
            if key.startswith(prefix):
                destination[device, client, key.removeprefix(prefix)] = size

    return totals | resident


def gpu_memory(process):
    return optional_sum(gpu_memory_regions(process).values())


def summarize_resources(samples, frames, ticks):
    if not samples:
        return {"processes": [], "idle": {"basis": None, "periods": [], "sources": []}}

    basis, idle = spans_idle(frames, samples[0]["mono_ns"], samples[-1]["mono_ns"])
    profiles = defaultdict(list)
    idle_profiles = defaultdict(list)
    last_seen = {}
    peaks = defaultdict(dict)

    for sample in samples:
        for process in sample["processes"]:
            key = identity(process)
            last_seen[key] = process
            metrics = {field: process[field] for field in ("pss_kib", "uss_kib", "rss_kib", "fds")}
            metrics["gpu_memory_bytes"] = gpu_memory(process)

            for field, value in metrics.items():
                if value is not None:
                    peaks[key][field] = max(peaks[key].get(field, 0), value)

    for begin, end, rows in intervals(samples, ticks):
        is_idle = any(begin >= span["start_ns"] and end <= span["end_ns"] for span in idle)

        for process, counters in rows:
            key = identity(process)
            profiles[key].append(counters)

            if is_idle:
                idle_profiles[key].append(counters)

    processes = []

    for key, process in last_seen.items():
        rows = profiles[key]
        processes.append(
            {
                "pid": process["pid"],
                "started": process["started"],
                "name": process["name"],
                "seconds_observed": sum(row["seconds"] for row in rows),
                "cpu_percent": rate(rows, "cpu_seconds", 100),
                "wakeups_per_s": rate(rows, "voluntary"),
                "involuntary_per_s": rate(rows, "involuntary"),
                "runqueue_ns": optional_sum(row["runqueue_ns"] for row in rows),
                "gpu_ns": optional_sum(row["gpu_ns"] for row in rows),
                "peak": peaks[key],
            }
        )

    sources = [
        {"pid": key[0], "name": last_seen[key]["name"], "wakeups_per_s": rate(rows, "voluntary")}
        for key, rows in idle_profiles.items()
    ]

    return {
        "processes": sorted(processes, key=lambda row: -(row["cpu_percent"] or 0)),
        "idle": {
            "basis": basis,
            "periods": idle,
            "sources": sorted(sources, key=lambda row: -(row["wakeups_per_s"] or 0)),
        },
    }
