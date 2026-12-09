"""Combine Chrome Trace Event exports on CLOCK_MONOTONIC."""

import json
from collections import defaultdict
from itertools import chain, pairwise

from .resources import delta, gpu_memory, intervals
from .gpu_clients import gpu_pass, observed
from .evidence import clock_mismatch
from .flows import commit_flows
from .repaint import WORK
from .diag_stats import KINDS as DIAGNOSIS_KINDS

REPAINT_EVENTS = WORK.keys() | {"repaint-wait", "surface-applied", "surface-buffer"}


def counter(name, ns, pid, args):
    return {
        "name": name,
        "cat": "system",
        "ph": "C",
        "pid": pid,
        "tid": 0,
        "ts": ns / 1000,
        "args": {key: value for key, value in args.items() if value is not None},
    }


def counters(samples, ticks):
    for sample in samples:
        stamp = sample["mono_ns"]
        system = sample["system"]

        for resource, fields in system["psi"].items():
            yield counter(f"PSI {resource}", stamp, 0, fields)

        if system["cpu_freq_khz"]:
            yield counter("CPU frequency (kHz)", stamp, 0, system["cpu_freq_khz"])

        if system["load"]:
            yield counter(
                "System load", stamp, 0, dict(zip(("1min", "5min", "15min"), system["load"]))
            )

        for process in sample["processes"]:
            memory = {key: process[key] for key in ("pss_kib", "uss_kib", "rss_kib", "fds")}
            memory["gpu_memory_bytes"] = gpu_memory(process)
            yield counter("Process resources", stamp, process["pid"], memory)

            if rollup := process.get("memory_rollup_kib"):
                yield counter("Memory rollup (KiB)", stamp, process["pid"], rollup)

    for _, end, rows in intervals(samples, ticks):
        for process, row in rows:
            cpu = row["cpu_seconds"]
            stats = {
                "cpu_percent": 100 * cpu / row["seconds"] if cpu is not None else None,
                "gpu_ns": row["gpu_ns"],
                "runqueue_ns": row["runqueue_ns"],
                "voluntary_switches": row["voluntary"],
            }
            yield counter("Process activity", end, process["pid"], stats)


def thread_counters(samples):
    for before, after in pairwise(samples):
        previous = {
            (process["pid"], process["started"], row["tid"], row["started"]): row
            for process in before["processes"]
            for row in process["threads"]
        }

        for process in after["processes"]:
            for row in process["threads"]:
                old = previous.get((process["pid"], process["started"], row["tid"], row["started"]))

                if old is None:
                    continue

                activity = counter(
                    f"{row['name']} ({row['tid']}) scheduler",
                    after["mono_ns"],
                    process["pid"],
                    {
                        key: delta(old[key], row[key])
                        for key in ("runqueue_ns", "voluntary", "involuntary")
                    },
                )
                activity["tid"] = row["tid"]
                yield activity


def first_ns(events):
    return min((round(event["ts"] * 1000) for event in events if "ts" in event), default=None)


def older(recording, data):
    """Session events from before the dump's own trace, streamed segment by segment."""
    stamp = first_ns(data["traceEvents"])
    pid = data.get("processId")

    if not recording or stamp is None or pid is None:
        return iter(())

    recording.count_trace(data["traceEvents"])

    return recording.events(pid, stamp)


def exports(
    paths, dropped, overwritten, applied, attribution, producers, capture, analyzer_kinds, recording
):
    for path in paths:
        data = json.loads(path.read_text())
        provenance = data.get("profile", {})
        producers[path.name] = {
            "pid": data.get("processId"),
            "process_start_ticks": data.get("processStartTicks"),
            "profile": provenance,
        }
        dropped[path.name] = data.get("droppedEvents")

        if "overwrittenEvents" in data:
            overwritten[path.name] = data["overwrittenEvents"]

        if clock_mismatch(capture, provenance):
            continue

        compositor = path.name == "wm.trace.json"
        gpu_lane = None

        history = older(recording, data) if compositor else iter(())

        if compositor and recording and recording.first_ns is not None:
            begin = provenance.get("start_ns")
            producers[path.name]["profile"] = {
                **provenance,
                "start_ns": min(begin, recording.first_ns) if begin else recording.first_ns,
            }

        for event in chain(history, data["traceEvents"]):
            if compositor and event.get("name") in analyzer_kinds:
                attribution["analyzer_events"][event["name"]].append(event)

            if event.get("ph") == "C" and event.get("name", "").startswith("memory:"):
                attribution["memory"].append(event)

            if compositor and event.get("name") in DIAGNOSIS_KINDS and event.get("ph") != "M":
                attribution["diagnosis"].append(event)

            if path.name == "wm.trace.json" and event.get("name") in REPAINT_EVENTS:
                attribution["repaint"].append(event)

            if path.name == "wm.trace.json" and event.get("name") in (
                "key-dispatch",
                "key-delivery-surface",
                "client-commit",
                "surface-commit",
                "event-handler",
                "capture-frame",
                "profile-marker",
                "pointer-motion",
                "motion-cpu",
                "compose-damage",
                "cursor-path",
                "cursor-refused",
            ):
                attribution[event["name"]].append(event)

            if path.name == "wm.trace.json" and event.get("name") in (
                "surface-applied",
                "surface-superseded",
                "output-frame",
            ):
                attribution["flow"].append(event)

            if path.name == "wm.trace.json" and event.get("name") == "surface-applied":
                args = event.get("args", {})
                surface, commit = args.get("arg0"), args.get("arg1")

                if isinstance(surface, int) and isinstance(commit, int):
                    applied.setdefault(surface, set()).add(commit)

            if path.name == "wm.trace.json" and observed(event):
                attribution["gpu_clients"].append(event)

            if path.name == "wm.trace.json" and gpu_pass(event):
                if gpu_lane is None:
                    gpu_lane = {"pid": event["pid"], "tid": 2147483647}
                    yield {
                        **gpu_lane,
                        "name": "thread_name",
                        "ph": "M",
                        "args": {"name": "Vulkan GPU"},
                    }

                event = {**event, **gpu_lane, "cat": "Vulkan"}

            yield event


def merge(directory, samples, ticks, target, capture, analyzer_kinds, recording=None):
    paths = sorted(directory.glob("*.trace.json"))
    dropped = {}
    overwritten = {}
    applied = {}
    attribution = defaultdict(list)
    attribution["analyzer_events"] = defaultdict(list)
    producers = {}
    events = chain(
        exports(
            paths,
            dropped,
            overwritten,
            applied,
            attribution,
            producers,
            capture,
            analyzer_kinds,
            recording,
        ),
        commit_flows(attribution),
        counters(samples, ticks),
        thread_counters(samples),
    )

    with target.open("w") as stream:
        stream.write('{"displayTimeUnit":"ns","traceEvents":[')
        separator = ""

        for event in events:
            stream.write(separator + json.dumps(event, separators=(",", ":"), allow_nan=False))
            separator = ","

        stream.write("]}")

    return dropped, overwritten, applied, attribution, producers
