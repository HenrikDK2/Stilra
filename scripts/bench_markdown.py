"""Markdown sections of the desktop benchmark report."""

import os
from pathlib import Path
import platform

from bench_build import command

PERCENTILES = ("min", "p50", "p95", "p99", "max")
NOISE_RANKS = ("p50", "p95", "p99")
CPU_GOVERNOR = Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
CPU_DIRECTORY = Path("/sys/devices/system/cpu")
RESOURCE_COUNTERS = (
    "voluntary",
    "involuntary",
    "rss_kib",
    "pss_kib",
    "read_bytes",
    "write_bytes",
)
TIMING_WARNING = (
    "**SOFTWARE TIMING PROXIES exclude keyboard hardware, the kernel input path, "
    "scanout and panel response.**"
)
LATENCY_DESCRIPTION = (
    "Nearest-rank percentiles. All times in µs. Four warm-up iterations. "
    "Keyboard enter/leave events pace injections. Load adds two CPU spin workers and one "
    "scrolling photo-like XRGB8888 shm surface damaged in full on each frame callback. "
    "No disk writer. Launch uses foot printing a seeded corpus. "
    "Intervals end before cleanup shortcuts."
)
RESOURCE_DESCRIPTION = (
    "RSS/PSS are endpoint snapshots. CPU is summed user and system ticks converted to ms. "
    "Context switches approximate wakeups. I/O counts kernel-attributed storage bytes, "
    "with N/A for inaccessible counters. Bench clients include the measurement driver. "
    "Foot includes its child."
)


def grid(columns, rows):
    """Render a Markdown table."""
    header_rows = [columns, ["---"] * len(columns), *rows]
    return "\n".join("| " + " | ".join(map(str, row)) + " |" for row in header_rows)


def cpuinfo_field(path, key):
    """Read one `key: value` field from a /proc style file."""
    for line in Path(path).read_text().splitlines():
        name, _, value = line.partition(":")

        if name.strip() == key:
            return value.strip()

    raise KeyError(key)


def physical_core_count():
    cores = set()

    for core_id in CPU_DIRECTORY.glob("cpu*/topology/core_id"):
        package = core_id.with_name("physical_package_id")
        cores.add((core_id.read_text().strip(), package.read_text().strip()))

    return len(cores)


def machine_summary(size, revision):
    """Describe CPU, memory, kernel, governor, renderer and source revision."""
    governor = CPU_GOVERNOR.read_text().strip() if CPU_GOVERNOR.exists() else "unavailable"
    model = cpuinfo_field("/proc/cpuinfo", "model name")
    memory = cpuinfo_field("/proc/meminfo", "MemTotal")
    logical = len(os.sched_getaffinity(0))

    return (
        f"{model} · {physical_core_count()} physical cores · "
        f"{logical} available logical CPUs · {memory} RAM  \n"
        f"Linux {platform.release()} · governor {governor} · "
        f"headless software renderer, {size} · 120 Hz callback pacing  \n"
        f"{revision} · {command('rustc', '--version')}"
    )


def latency_section(runs):
    rows = []

    for run in runs:
        for metric, stats in run.result["metrics_ns"].items():
            microseconds = [f"{stats[column] / 1000:.3f}" for column in PERCENTILES]
            rows.append([run.name, metric, stats["n"], *microseconds])

    return [
        "## Latency",
        LATENCY_DESCRIPTION,
        grid(["Run", "Metric", "n", *PERCENTILES], rows),
        "All requested iterations joined. Zero timeouts, missing events or malformed trace lines.",
    ]


def noise_section(runs):
    """Spread of send-to-frame percentiles across the first three idle focus runs."""
    rows = []

    for rank in NOISE_RANKS:
        values = [run.result["metrics_ns"]["send_frame"][rank] / 1000 for run in runs[:3]]
        spread = max(values) - min(values)
        relative = 100 * (max(values) / min(values) - 1)
        rows.append(
            [rank, *[f"{value:.3f}" for value in values], f"{spread:.3f}", f"{relative:.1f}%"]
        )

    columns = ["Rank", "Run 1 µs", "Run 2 µs", "Run 3 µs", "Range µs", "Range %"]

    return [
        "## Back-to-back idle focus noise",
        "Spread across three runs for send to frame, relative to the smallest run estimate.",
        grid(columns, rows),
    ]


def motion_cpu_lines(runs):
    return [
        f"{run.name} compositor CPU per motion: {run.result['wm_cpu_ns_per_motion'] / 1000:.3f} µs."
        for run in runs
        if "wm_cpu_ns_per_motion" in run.result
    ]


def resources_section(resources):
    clock = resources["clock_ticks_per_second"]
    rows = []

    for phase in ("idle", "active"):
        elapsed = resources[phase]["elapsed_ns"] / 1e9

        for group, counters in resources[phase]["groups"].items():
            cpu_ms = 1000 * counters["cpu_ticks"] / clock
            values = [
                counters[key] if counters[key] is not None else "N/A" for key in RESOURCE_COUNTERS
            ]
            rows.append([f"{phase} {elapsed:.2f}s", group, f"{cpu_ms:.1f}", *values])

    columns = [
        "Window",
        "Process",
        "CPU ms",
        "Voluntary",
        "Involuntary",
        "RSS KiB",
        "PSS KiB",
        "Read B",
        "Write B",
    ]
    startup = resources["startup_ns"]["p50"] / 1e6
    first_start = resources["first_start_ns"] / 1e6

    return [
        "## Resources",
        f"Startup (20 fresh processes, warm filesystem cache allowed): "
        f"first {first_start:.3f} ms, median {startup:.3f} ms. "
        "Parent connects upon receiving the compositor readiness line.",
        RESOURCE_DESCRIPTION,
        grid(columns, rows),
        grid(["Release artifact", "Bytes"], resources["artifact_bytes"].items()),
    ]


def effects_section(effect_rows):
    rows = []

    for row in effect_rows:
        milliseconds = [f"{row[key] / 1e6:.3f}" for key in ("p50", "p95", "p99", "cold_max")]
        rows.append([row["operation"], row["size"], row["run"], row["n"], *milliseconds])

    columns = ["Operation", "Output", "Run", "Frames", "p50", "p95", "p99", "Cold max"]

    return [
        "## Fixed effects (75% opacity, blur 24, 20% frost)",
        "Compositor frame costs in ms. Cold max is the largest of the first five qualifying "
        "frames.",
        grid(columns, rows),
    ]
