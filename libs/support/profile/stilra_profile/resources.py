"""Interval metrics from cumulative process counters."""

from collections import defaultdict
from itertools import pairwise

from .services import write_service_evidence as write_service_evidence

IO_FIELDS = ("read_bytes", "write_bytes")
FAULT_FIELDS = ("minor_faults", "major_faults")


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
        key: optional_sum(delta(previous.get(key), row.get(key)) for previous, row in pairs)
        for key in ("voluntary", "involuntary", "runqueue_ns", "scheduled")
    }
    engines = before["gpu_engine_ns"]
    gpu_ns = optional_sum(
        delta(engines.get(engine), now) for engine, now in after["gpu_engine_ns"].items()
    )
    cpu_ticks = delta(before["utime"] + before["stime"], after["utime"] + after["stime"])
    user, system = (delta(before[key], after[key]) for key in ("utime", "stime"))
    split = cpu_ticks is not None and user is not None and system is not None

    return {
        "seconds": duration,
        "cpu_seconds": cpu_ticks / ticks if cpu_ticks is not None else None,
        "user_seconds": user / ticks if split else None,
        "system_seconds": system / ticks if split else None,
        "gpu_ns": gpu_ns,
        **{
            key: delta(before.get("io_bytes", {}).get(key), after.get("io_bytes", {}).get(key))
            for key in IO_FIELDS
        },
        **{key: delta(before.get(key), after.get(key)) for key in FAULT_FIELDS},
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


def idle_energy(samples, idle):
    readings = []
    available = any(sample.get("system", {}).get("energy_domains") for sample in samples)

    for before, after in pairwise(samples):
        begin, end = before["mono_ns"], after["mono_ns"]

        if end <= begin or not any(
            begin >= span["start_ns"] and end <= span["end_ns"] for span in idle
        ):
            continue

        old = before.get("system", {}).get("energy_domains", {})
        current = after.get("system", {}).get("energy_domains", {})

        for key in old.keys() & current.keys():
            earlier, later = old[key], current[key]

            if earlier["name"] != later["name"]:
                continue

            energy = delta(earlier["energy_uj"], later["energy_uj"])
            readings.append(
                {
                    "domain": key,
                    "name": later["name"],
                    "start_ns": begin,
                    "end_ns": end,
                    "energy_uj": energy,
                }
            )

    return {
        "status": "sampled" if available else "unavailable",
        "reason": None if available else "no readable powercap energy counter",
        "intervals": readings,
    }


def mean_runqueue_ns(rows):
    matched = [
        row for row in rows if row["scheduled"] is not None and row["runqueue_ns"] is not None
    ]
    scheduled = sum(row["scheduled"] for row in matched)

    return sum(row["runqueue_ns"] for row in matched) / scheduled if scheduled else None


def summarize_resources(samples, frames, ticks):
    if not samples:
        return {
            "processes": [],
            "idle": {"basis": None, "periods": [], "sources": [], "energy": idle_energy([], [])},
        }

    basis, idle = spans_idle(frames, samples[0]["mono_ns"], samples[-1]["mono_ns"])
    profiles = defaultdict(list)
    idle_profiles = defaultdict(list)
    last_seen = {}
    first_seen = {}
    peaks = defaultdict(dict)

    for sample in samples:
        for process in sample["processes"]:
            key = identity(process)
            last_seen[key] = process
            first_seen.setdefault(key, sample["mono_ns"])
            metrics = {field: process[field] for field in ("pss_kib", "uss_kib", "rss_kib", "fds")}
            metrics.update(process.get("memory_rollup_kib", {}))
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
                "first_sample_ns": first_seen[key],
                "seconds_observed": sum(row["seconds"] for row in rows),
                "cpu_percent": rate(rows, "cpu_seconds", 100),
                "user_percent": rate(rows, "user_seconds", 100),
                "system_percent": rate(rows, "system_seconds", 100),
                "wakeups_per_s": rate(rows, "voluntary"),
                "involuntary_per_s": rate(rows, "involuntary"),
                "runqueue_ns": optional_sum(row["runqueue_ns"] for row in rows),
                "mean_runqueue_ns_per_schedule": mean_runqueue_ns(rows),
                **{
                    field: optional_sum(row[field] for row in rows)
                    for field in IO_FIELDS + FAULT_FIELDS
                },
                "gpu_ns": optional_sum(row["gpu_ns"] for row in rows),
                "peak": peaks[key],
            }
        )

    sources = [
        {
            "pid": key[0],
            "started": key[1],
            "name": last_seen[key]["name"],
            "wakeups_per_s": rate(rows, "voluntary"),
            "mean_runqueue_ns_per_schedule": mean_runqueue_ns(rows),
        }
        for key, rows in idle_profiles.items()
    ]

    return {
        "processes": sorted(processes, key=lambda row: -(row["cpu_percent"] or 0)),
        "idle": {
            "basis": basis,
            "periods": idle,
            "energy": idle_energy(samples, idle),
            "sources": sorted(sources, key=lambda row: -(row["wakeups_per_s"] or 0)),
        },
    }
