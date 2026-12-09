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
    copies = [e.get("dur", 0) / 1000 for e in named("commit-copy", "X")]
    commits = len(named("client-commit", "X"))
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
        cpu_frames=cpu_frames(events),
        gpu_frames=len(named("submit", "X")),
        readbacks=len(named("surface-readback", "X")),
        directory=str(directory),
        **memory,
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
