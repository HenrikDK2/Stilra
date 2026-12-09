"""bench-idle owner-desktop tables, variance and regression limits.

Limits live in `idle_limits.json` next to this file, keyed by cargo profile, then
`scenario/mode`. A limit is max(mean + max(3 sd, 25 % of the mean), 1.15 x the worst run)
plus a per-metric floor: separate invocations drift more than runs within one, and the
profiled pixels sample is bimodal in HDR. `bench-idle --write-limits` rewrites them from the
current runs (>= 5 runs; pool invocations by merging `runs.json`); later items lower their rows.
"""

import json
from pathlib import Path
import statistics

LIMITS = Path(__file__).with_name("idle_limits.json")
# Gated metric -> absolute floor added to its limit.
SLACK = {
    "cpu": 0.5,
    "wakes_s": 5.0,
    "faults_s": 20.0,
    "turns_per_frame": 0.5,
    "pixels": 2.0,
    "rss": 10.0,
    # callback-loop: loop turns per client callback cycle; strace-counted syscalls per turn.
    "turns_per_cycle": 0.1,
    "syscalls_per_turn": 0.5,
    # kms-frames (E2/C4a): `gpu frame fence` wakes/s and main-thread `fence` spans per frame.
    "fence_wakes_s": 0.5,
    "fence_spans_per_frame": 0.05,
    # workspace-roundtrip: wm PSS growth after the trip, `pixels` PSS and parked pixels after.
    "pss_growth": 4.0,
    "pss_growth_ex_texture": 4.0,
    "pixels_after": 2.0,
    "parked_after": 2.0,
}
# notification: daemon wakes and commits per second, wm frames and loop turns per second,
# while the countdown bar runs and while hover pauses it.
for _window in ("countdown", "paused"):
    SLACK |= {
        f"{_window}_daemon_wakes_s": 5.0,
        f"{_window}_daemon_commits_s": 2.0,
        f"{_window}_frames_s": 1.0,
        f"{_window}_wm_turns_s": 5.0,
    }
COLUMNS = (
    ("utime %", "utime", 2),
    ("stime %", "stime", 2),
    ("wakes/s", "wakes_s", 1),
    ("turns/s", "turns_s", 1),
    ("frames/s", "frames_s", 1),
    ("turns/frame", "turns_per_frame", 2),
    ("faults/s", "faults_s", 0),
    ("pixels MiB", "pixels", 1),
    ("RSS MiB", "rss", 1),
)


def fill_pixels(plain, profiled):
    """Where the kernel drops anon VMA names, take `stilra:pixels` PSS from the profiled run's
    region table (one sample; the profiler does not allocate pixels). Returns the source."""
    if all(run["pixels"] is not None for run in plain):
        return "smaps label"

    for run in plain:
        run["pixels"] = profiled["profile"]["pixels"]
        run["vk-host-import"] = profiled["profile"]["vk_host_import"]

    return "profiler region table"


def fill_syscalls(plain, traced):
    """Syscalls per turn come from the separate strace pass (strace slows the wm, so it never
    shares a window with the gated CPU and wakes)."""
    for run in plain:
        # strace inflates the turn counter (ptrace stops), so convert via untraced turns/cycle.
        run["syscalls_per_cycle"] = traced["syscalls_per_cycle"]
        run["syscalls_per_turn"] = traced["syscalls_per_cycle"] / run["turns_per_cycle"]


def fill_fence(plain, profiled):
    """E2 gate values come from the profiled window's trace (never from /proc)."""
    for run in plain:
        run["fence_wakes_s"] = profiled["profile"]["frame_fence_wakes_s"]
        run["fence_spans_per_frame"] = profiled["profile"]["fence_spans_per_frame"]


def describe_fence(label, profiled):
    profile = profiled["profile"]
    scanout = (
        "GPU frames: the gate is live"
        if profile["gpu_frames"]
        else "no GPU frames on this path (lavapipe has no scanout targets): the gate is vacuous"
    )

    return [
        f"  {label} E2: {profile['fence_spans']} main-thread fence spans"
        f" ({profile['fence_spans_per_frame']:.2f}/frame), 'gpu frame fence' wakes"
        f" {profile['frame_fence_wakes_s']:.1f}/s, GPU frames {profile['gpu_frames']}; {scanout}"
    ]


def describe_syscalls(label, plain, traced):
    top = ", ".join(f"{name} {rate:.2f}" for name, rate in traced["syscalls_top"].items())

    return [
        f"  {label} syscalls (strace -c -f over {traced['cycles_s']:.0f} cycles/s):"
        f" {traced['syscalls_per_cycle']:.2f}/cycle = {mean(plain, 'syscalls_per_turn'):.2f}/turn"
        f" at {mean(plain, 'turns_per_cycle'):.2f} turns/cycle; per cycle: {top}"
    ]


def spread(runs, key):
    values = [run[key] for run in runs if run.get(key) is not None]

    if not values:
        return None

    deviation = statistics.stdev(values) if len(values) > 1 else 0.0

    return dict(mean=statistics.fmean(values), sd=deviation, min=min(values), max=max(values))


def cell(summary, digits):
    if summary is None:
        return "-"

    return f"{summary['mean']:.{digits}f} ±{summary['sd']:.{digits}f}"


def header():
    names = " | ".join(name for name, _, _ in COLUMNS)

    return f"| scenario | {names} |\n|---|" + "---:|" * len(COLUMNS)


def row(label, runs):
    cells = " | ".join(cell(spread(runs, key), digits) for _, key, digits in COLUMNS)

    return f"| {label} | {cells} |"


def limit(summary, key):
    spread_room = summary["mean"] + max(3 * summary["sd"], 0.25 * summary["mean"])

    return max(spread_room, 1.15 * summary["max"]) + SLACK[key]


def load_limits(profile=None):
    """Stored limits: {cargo profile: {scenario/mode: entry}}, or one profile's rows.

    Each build profile has its own rows: lavapipe saturates the CPU in the compose
    scenarios, so bench-fast and release settle into different frame rates and costs."""
    stored = json.loads(LIMITS.read_text()) if LIMITS.exists() else {}

    return stored if profile is None else stored.get(profile, {})


def check(label, runs, limits):
    """Failures of `runs` against the stored limits of `label`."""
    stored = limits.get(label)

    if stored is None:
        return [f"{label}: no baseline limits for this build profile (bench-idle --write-limits)"]

    failures = []

    for key, bound in stored["limits"].items():
        summary = spread(runs, key)

        if summary is not None and summary["mean"] > bound:
            failures.append(f"{label}: {key} {summary['mean']:.2f} > {bound:.2f}")

    return failures


def baseline(runs):
    """Limits and the baseline they came from, for `idle_limits.json`."""
    entry = {"limits": {}, "baseline": {}, "runs": len(runs)}

    for key in SLACK:
        summary = spread(runs, key)

        if summary is not None:
            entry["limits"][key] = round(limit(summary, key), 2)
            entry["baseline"][key] = {name: round(value, 3) for name, value in summary.items()}

    return entry


def write_limits(entries, directory, profile):
    """Merge `entries` into the stored limits of `profile` and write them to `directory`
    (the sandbox mounts the source read-only); the caller copies the file over `LIMITS`."""
    limits = load_limits()
    rows = limits.setdefault(profile, {})
    rows.update(entries)
    limits[profile] = dict(sorted(rows.items()))
    target = Path(directory) / LIMITS.name
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(dict(sorted(limits.items())), indent=1) + "\n")

    return target


def mean(runs, key):
    summary = spread(runs, key)

    return summary["mean"] if summary else 0.0


def describe(label, plain, profiled):
    """Evidence lines: E1/E3 means of the plain runs, then the profiled run's details."""
    lines = []
    profile = profiled.get("profile")

    if mean(plain, "commits"):
        lines.append(
            f"  {label} E1: {mean(plain, 'commits') / mean(plain, 'seconds'):.1f} commits/s,"
            f" {mean(plain, 'faults_per_commit'):.0f} faults/commit"
        )

    if mean(plain, "cycles_s"):
        cycles, turns = mean(plain, "cycles_s"), mean(plain, "turns_per_cycle")
        cost, cpu = mean(plain, "cpu_per_cycle_us"), mean(plain, "cpu")
        lines.append(
            f"  {label} E3: {cycles:.1f} cycles/s, {turns:.2f} turns/cycle,"
            f" {cost:.0f} us CPU/cycle, CPU {cpu:.2f} %"
        )

    if profile:
        sources = ", ".join(f"{name} {rate:.1f}" for name, rate in profile["sources"].items())
        lines.append(f"  {label} wakes/s by source: {sources}")
        lines.append(
            f"  {label} profiled: turns/frame {profile['turns_per_frame'] or 0:.2f}, presented/s"
            f" {profile['presented_s']:.1f}, commits/s {profile['commits_s']:.1f}, copies"
            f" {profile['copies']} at {profile['copy_ms_per_commit']:.2f} ms/commit (max"
            f" {profile['copy_ms_max']:.2f}), CPU-scale frames {profile['cpu_frames']},"
            f" GPU frames {profile['gpu_frames']}, readbacks {profile['readbacks']}"
        )
        misses = ", ".join(f"{cause} {n}" for cause, n in profile["misses"].items()) or "none"
        lines.append(
            f"  {label} main-thread commit: wall p50 {profile['commit_ms_p50']:.3f} ms, p99"
            f" {profile['commit_ms_p99']:.3f} ms, CPU p50 {profile['commit_cpu_ms_p50']:.3f} ms,"
            f" p99 {profile['commit_cpu_ms_p99']:.3f} ms, queued apply p99"
            f" {profile['apply_ms_p99']:.3f} ms; off-thread copies"
            f" {profile['offthread_copies']} at p50 {profile['offthread_copy_ms_p50']:.2f} ms;"
            f" frame misses: {misses}"
        )
        lines.append(
            f"  {label} commit to frame: p50 {profile['commit_flip_ms_p50']:.2f} ms"
            f" ({profile['commit_flip_periods_p50']:.2f} refreshes), p99"
            f" {profile['commit_flip_ms_p99']:.2f} ms ({profile['commit_flip_periods_p99']:.2f})"
        )
        lines.append(
            f"  {label} E9 pixels: PSS {profile['pixels']:.1f} MiB (surface copies"
            f" {profile['pixel_copies']:.1f}, software canvas {profile['software_canvas']:.1f}),"
            f" vk-host-import {profile['vk_host_import']:.1f}"
        )

        if profile.get("report_error"):
            lines.append(f"  {label} profile report.md failed: {profile['report_error']}")

    classes = ("memfd/shm", "heap/anon", "driver-libs", "files")
    lines.append(f"  {label} PSS MiB: " + ", ".join(f"{k} {mean(plain, k):.1f}" for k in classes))

    return lines
