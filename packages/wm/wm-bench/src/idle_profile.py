"""Window evidence from one profiled bench-idle run: the dumped `wm.trace.json` spans.

Only spans inside the measured window count. Trace timestamps are CLOCK_MONOTONIC
microseconds, the clock of `time.monotonic()`. The dump does not depend on `report.json`,
so a failure in the report renderer loses no evidence.
"""

import json
from pathlib import Path

from stilra_profile import spanmap


def source(token):
    """Wake source name of a main-loop token, as the profile report names it."""
    return spanmap.token_name(token)


def inside(event, start_us, end_us):
    return start_us <= event["ts"] < end_us


def cpu_frames(events):
    """Composed frames that ran the CPU `scale` stage (software scene or CPU resample)."""
    scales = [e for e in events if e["name"] == "scale" and e["ph"] == "X"]
    count = 0

    for frame in (e for e in events if e["name"] == "compose" and e["ph"] == "X"):
        end = frame["ts"] + frame.get("dur", 0)
        count += any(frame["ts"] <= s["ts"] < end for s in scales)

    return count


def evidence(directory, start, end):
    """Wakes by source, loop turns, frames, copies and readbacks within [start, end) seconds."""
    directory = Path(directory)
    trace = json.loads((directory / "wm.trace.json").read_text())
    start_us, end_us = start * 1e6, end * 1e6
    events = [e for e in trace["traceEvents"] if "ts" in e and inside(e, start_us, end_us)]
    seconds = end - start
    sources = {}

    def named(kind, ph):
        return [e for e in events if e["name"] == kind and e["ph"] == ph]

    for handler in named("event-handler", "X"):
        name = source(handler.get("args", {}).get("arg0", 0) or 0)
        sources[name] = sources.get(name, 0) + 1 / seconds

    memory = regions(directory)
    main = main_thread(events)
    copies = [e.get("dur", 0) / 1000 for e in named("commit-copy", "X") if e["tid"] == main]
    commits = len(named("client-commit", "X"))
    # Main-thread cost of a commit: the request itself, and the apply of a commit that
    # waited in the deferred queue (dma-buf fence or off-thread shm copy).
    commit_ms = [e.get("dur", 0) / 1000 for e in named("client-commit", "X")]
    # Thread CPU of each commit request: the wall time above includes preemption.
    commit_cpu = [e.get("args", {}).get("arg1", 0) / 1e6 for e in named("commit-cpu", "i")]
    apply_ms = [e.get("dur", 0) / 1000 for e in named("queued-apply", "X")]
    offthread = [e.get("dur", 0) / 1000 for e in named("shm-copy", "X")]
    presented = len(named("output-frame", "i"))
    turns = len(named("event-handler", "X"))

    return dict(
        sources=dict(sorted(sources.items(), key=lambda item: -item[1])),
        turns_s=turns / seconds,
        presented_s=presented / seconds,
        turns_per_frame=turns / presented if presented else None,
        commits_s=commits / seconds,
        copies=len(copies),
        copy_ms_per_commit=sum(copies) / commits if commits else 0.0,
        copy_ms_max=max(copies, default=0.0),
        commit_ms_p50=percentile(commit_ms, 50),
        commit_ms_p99=percentile(commit_ms, 99),
        commit_cpu_ms_p50=percentile(commit_cpu, 50),
        commit_cpu_ms_p99=percentile(commit_cpu, 99),
        apply_ms_p99=percentile(apply_ms, 99),
        offthread_copies=len(offthread),
        offthread_copy_ms_p50=percentile(offthread, 50),
        misses=misses(directory, start_us * 1000, end_us * 1000),
        **latency(directory, start_us * 1000, end_us * 1000),
        cpu_frames=cpu_frames(events),
        gpu_frames=len(named("submit", "X")),
        readbacks=len(named("surface-readback", "X")),
        # `fence` spans run on the main thread: a per-frame wait is E2 (C4a removed it).
        fence_spans=len(named("fence", "X")),
        fence_spans_per_frame=len(named("fence", "X")) / presented if presented else 0.0,
        frame_fence_wakes_s=sources.get("gpu frame fence", 0.0),
        directory=str(directory),
        **memory,
    )


def main_thread(events):
    """Thread id of the event loop: the one running `event-handler` spans."""
    handlers = [e["tid"] for e in events if e["name"] == "event-handler"]

    return max(set(handlers), key=handlers.count) if handlers else None


def percentile(values, rank):
    """Nearest-rank percentile of `values`, 0.0 when empty."""
    if not values:
        return 0.0

    ordered = sorted(values)

    return ordered[min(len(ordered) - 1, max(0, round(rank / 100 * len(ordered)) - 1))]


def misses(directory, start_ns, end_ns):
    """Missed frames inside the window by primary cause, from `frames.jsonl`."""
    path = Path(directory) / "frames.jsonl"
    causes = {}

    if not path.exists():
        return causes

    for text in path.read_text().splitlines():
        frame = json.loads(text)
        at = frame.get("frame_ns") or 0
        cause = frame.get("primary_cause")
        missed = frame.get("missed_vblank") or frame.get("miss_reason")

        if missed and cause and cause != "idle" and start_ns <= at < end_ns:
            causes[cause] = causes.get(cause, 0) + 1

    return causes


def latency(directory, start_ns, end_ns):
    """Latency from the newest commit a frame shows to that frame (flip on KMS, composite
    headless), in ms and in refresh periods."""
    path = Path(directory) / "frames.jsonl"
    rows = []

    for text in path.read_text().splitlines() if path.exists() else ():
        frame = json.loads(text)
        at, spent = frame.get("frame_ns") or 0, frame.get("commit_to_flip_ns")
        received, shown = frame.get("last_commit_received_ns"), frame.get("composited_ns")

        if spent is None and received and shown:
            spent = max(0, shown - received)

        if spent is not None and start_ns <= at < end_ns:
            rows.append((spent / 1e6, spent / (frame.get("refresh_ns") or 1)))

    ms, periods = [row[0] for row in rows], [row[1] for row in rows]

    return dict(
        commit_flip_ms_p50=percentile(ms, 50),
        commit_flip_ms_p99=percentile(ms, 99),
        commit_flip_periods_p50=percentile(periods, 50),
        commit_flip_periods_p99=percentile(periods, 99),
    )


def regions(directory):
    """PSS MiB of the wm's labelled regions at the dump, from the profiler's own region table
    (it matches smaps by address, so it works where the kernel drops anon VMA names), and
    the tracked pixel gauges."""
    snapshot = json.loads((directory / "memory.snapshot.json").read_text())
    classes = {row["class"]: row["pss_kib"] / 1024 for row in snapshot["kernel"]["classes"]}
    gauges = {}

    for row in snapshot["categories"]:
        name = row["name"].removeprefix("memory:")
        gauges[name] = gauges.get(name, 0) + row["bytes"] / 2**20

    return dict(
        pixels=classes.get("named:pixels", 0.0),
        vk_host_import=classes.get("named:vk-host-import", 0.0),
        pixel_copies=gauges.get("Surface pixel copy", 0.0),
        software_canvas=gauges.get("Software canvas", 0.0),
    )
