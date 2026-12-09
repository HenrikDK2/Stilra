"""Rebuild the merged trace and compact owner report from raw artifacts."""

import json
from pathlib import Path
from tempfile import NamedTemporaryFile

from . import (
    commit_report,
    extras,
    frame_misses,
    glance,
    gpu_clients,
    idle_budget,
    idle_motion,
    input_split,
    memory,
    memory_components,
    pacing,
    repaint,
)
from .analysis import summarize_frames
from .attribution import summarize_attribution
from .report_lines import (
    display,
    frame_line,
    output_lines,
    percentiles,
    process_line,
    session_lines,
)
from .compare import frame_metrics
from .evidence import coverage, exit_evidence, sidecars
from .frame_evidence import FRAME_ANALYZER
from .perf import hot_functions
from . import phases, session_segments
from .resources import summarize_resources, write_service_evidence
from .stacks import ANALYZER as STACK_ANALYZER
from .trace import merge

# Each registration supplies required compositor event kinds and a callback
# taking (directory, events_by_kind, capture, session, coverage, frames).
ANALYZERS = (
    (gpu_clients.KINDS, gpu_clients.analyze),
    STACK_ANALYZER,
    FRAME_ANALYZER,
    ((), write_service_evidence),
)


def jsonl(path):
    with path.open() as stream:
        return [json.loads(line) for line in stream if line.strip()]


def atomic(directory, name, write):
    # Report reruns can overlap. Use unique temp files next to their targets.
    with NamedTemporaryFile(dir=directory, delete=False) as stream:
        temporary = Path(stream.name)

    try:
        result = write(temporary)
        temporary.replace(directory / name)
        return result
    finally:
        temporary.unlink(missing_ok=True)


def markdown(data):
    capture = data["capture"]
    idle = data["idle"]
    lines = [
        "# Stilra profile",
        "",
        f"{capture['duration_ns'] / 1e9:.2f} s · collector "
        f"{capture['collector_cpu_percent']:.3f}% of one CPU during sampling",
        *([span["line"], *span["lines"]] if (span := data.get("session_span")) else []),
        "",
        *glance.markdown(data["diagnosis"]),
        *input_split.markdown(data.get("input_split")),
        *idle_budget.markdown(data.get("idle_budget")),
        *idle_motion.markdown(data.get("idle_motion")),
        "",
        "## Findings",
        *[f"- {row['evidence']}" for row in data["findings"][:12]],
    ]

    frame_coverage = data["coverage"]["frames"]

    if frame_coverage["status"] != "complete":
        lines.append(f"- Frame evidence {frame_coverage['status']}: {frame_coverage['reason']}.")

    if not data["findings"] and frame_coverage["status"] == "complete":
        lines.append("No classified deadline misses or dominant compose stages were observed.")

    if trigger := capture.get("trigger"):
        lines.extend(["", f"Capture trigger: {trigger}"])

    if loss := sum(value for value in data["dropped_events"].values() if isinstance(value, int)):
        lines.append(
            f"- Trace dropped {loss} events. Frame and latency coverage may be incomplete."
        )

    if overwritten := data["overwritten_events"].get("wm.trace.json"):
        lines.append(
            f"- Compositor ring overwrote {overwritten:,} events. Rates cover retained presents."
        )

    if missing := capture.get("missing_component_dumps"):
        lines.extend(
            f"- Component trace unavailable for PID {pid} ({reason})"
            for pid, reason in list(missing.items())[:10]
        )

    lines.extend(session_lines(data["session"]))
    lines.extend(repaint.markdown(data["cadence"], data["surface_paths"]))
    lines.extend(pacing.markdown(data["pacing"]))
    lines.extend(output_lines(data["outputs"]))
    lines.extend(phases.markdown(data["phases"]))
    lines.extend(frame_misses.markdown(data["frame_misses"]))
    lines.extend(["", "## Worst frames", *map(frame_line, data["worst_frames"])])
    lines.extend(["", "## Processes", *map(process_line, data["processes"][:24])])
    lines.extend(memory.markdown(data["memory"]))
    lines.extend(extras.markdown(data["extras"]))
    lines.extend(commit_report.markdown(data.get("commit_rate")))

    attribution = data["attribution"]
    keyboard = attribution["keyboard_input"]

    if keyboard["rendered_candidates"]:
        lines.extend(
            [
                "",
                f"## Keyboard ({keyboard['rendered_candidates']} inferred frame matches)",
                f"- Delivery→commit {percentiles(keyboard['delivery_to_commit_ns'])} ms"
                f" · dispatch→present {percentiles(keyboard['dispatch_to_present_ns'])} ms",
            ]
        )

    for stream, timing in list(attribution["capture_ns_by_stream"].items())[:12]:
        lines.append(
            f"- Capture stream {stream} · copy {percentiles(timing['copy_ns'])} ms"
            f" · worker {percentiles(timing['worker_ns'])} ms"
        )

    lines.extend(["", "## Apps and surfaces (applied commits/s and latency in ms)"])

    for row in sorted(data["apps"], key=lambda row: -row["commits"])[:16]:
        lines.append(
            f"- {row['app_id']} · {display(row['commits_per_s'])}"
            f" · {percentiles(row['commit_to_photon_ns'])}"
        )

    identities = data["diagnosis"]["surfaces"]

    for row in sorted(data["surfaces"], key=lambda row: -row["commits"])[:24]:
        who = identities.get(row["surface_id"], {})
        label = who.get("label") or f"{row['app_id'] or '?'} #{row['surface_id']}"
        lines.append(
            f"- {label}{' · ' + who['exe'] if who.get('exe') else ''}"
            f" · {display(row['commits_per_s'])}"
            f" · {percentiles(row['commit_to_photon_ns'])}"
        )

    lines.extend(gpu_clients.markdown(data))

    basis = idle["basis"] or "unavailable"
    lines.extend(["", f"## Idle ({len(idle['periods'])} gaps of at least 2 s, {basis})"])

    for row in idle["sources"][:20]:
        lines.append(
            f"- {row['name']} ({row['pid']}) · {display(row['wakeups_per_s'], suffix='/s')}"
            " voluntary context switches"
        )

    if not idle["sources"]:
        lines.append("No full sampling intervals inside measured idle gaps.")

    if data["hot_functions"]:
        lines.extend(["", "## perf hot functions", *[f"- {row}" for row in data["hot_functions"]]])

    return "\n".join(" ".join(line.splitlines()) for line in lines) + "\n"


def report(directory, *, runtime=None):
    """Create viewable artifacts from an existing recording. Return the report data."""
    directory = Path(directory)

    if directory.is_file():  # a profile zip: unpack beside it, report the capture inside
        directory = session_segments.unpack(directory)

    samples = jsonl(directory / "samples.jsonl")
    frames = jsonl(directory / "frames.jsonl")
    capture = json.loads((directory / "capture.json").read_text())
    recording = session_segments.Recording(directory) if capture.get("mode") == "rolling" else None

    if recording and recording.first_ns and recording.last_ns:
        # `profile-dump` saves from cutoff 0: the capture is the whole session, not "since boot".
        end = capture.get("start_mono_ns", 0) + capture["duration_ns"]
        capture["start_mono_ns"] = recording.first_ns
        capture["duration_ns"] = max(end, recording.last_ns) - recording.first_ns
    else:
        recording = None

    session_file = directory / "session.json"
    session = json.loads(session_file.read_text()) if session_file.exists() else {}
    ticks = capture["clock_ticks"]
    kinds = {kind for names, _ in ANALYZERS for kind in names}
    dropped, overwritten, applied, events, producers = atomic(
        directory,
        "trace.json",
        lambda path: merge(directory, samples, ticks, path, capture, kinds, recording),
    )
    producer = producers.get("wm.trace.json", {})
    capture["process_start_ticks"] = producer.get("process_start_ticks")
    sources = coverage(capture, producers, dropped, overwritten, samples, directory)
    span = None

    if recording:
        # Frame rows come from the dump's snapshot (newest samples): say so rather than imply
        # they cover the whole session.
        newest = min((frame["frame_ns"] for frame in frames), default=None)
        span = recording.summary(newest, capture["start_mono_ns"] + capture["duration_ns"])

        if sources["frames"]["status"] == "complete" and (
            newest is None or newest > recording.first_ns
        ):
            sources["frames"] = {
                **sources["frames"],
                "status": "partial",
                "reason": "frames.jsonl covers only the newest part of the session",
            }

    if runtime is not None:
        atomic(
            directory,
            "capture.json",
            lambda path: path.write_text(json.dumps(capture, indent=2) + "\n"),
        )

    if runtime is not None and capture.get("boot_id"):
        live = {(row["pid"], row["process_start_ticks"]) for row in producers.values()}

        for name, tail in exit_evidence(runtime, capture, live):
            atomic(directory, name, lambda path: path.write_text(json.dumps(tail) + "\n"))

    if sources["frames"]["status"] == "unavailable":
        frames = []

    begin = capture.get("start_mono_ns", 0)
    end = begin + capture["duration_ns"]
    repaint_events = events.get("repaint", ())
    repaint.evidence(repaint_events, frames)
    data = {
        "version": 1,
        "session_span": span,
        "session": {
            "wayland_display": capture["wayland_display"],
            "os_release": capture["os_release"],
            **capture.get("diagnostics", {}),
            **session,
        },
        "capture": capture,
        "coverage": sources,
        "frame_outcome": "observed"
        if sources["frames"]["status"] == "complete"
        else "inconclusive",
        "comparison_outputs": frame_metrics(frames, begin, end),
        "dropped_events": dropped,
        "overwritten_events": overwritten,
        "cadence": repaint.cadence(
            repaint_events, frames, capture, session, samples, overwritten.get("wm.trace.json", 0)
        ),
        "surface_paths": repaint.surface_paths(repaint_events),
        "pacing": pacing.summarize(events.get("pointer-motion", ()), frames, capture),
        "attribution": summarize_attribution(events, frames),
        "phases": phases.summarize(events.get("profile-marker", ()), frames)
        if capture.get("scenario")
        else [],
        **summarize_frames(frames, applied, capture["duration_ns"] / 1e9),
        **summarize_resources(samples, frames, ticks),
        "hot_functions": hot_functions(directory),
    }
    gpu_state = directory / "gpu-state.jsonl"
    clocks = jsonl(gpu_state) if gpu_state.exists() else []
    data.update(
        gpu_clients.summarize(
            events.get("gpu_clients", []),
            data["surfaces"],
            frames,
            clocks,
            capture["duration_ns"] / 1e9,
        )
    )
    data["findings"].extend(gpu_clients.clock_findings(data["gpu_clocks"], clocks))
    data["frame_misses"] = frame_misses.summary(frames)
    data["extras"] = extras.load(directory)
    data["idle_budget"] = idle_budget.summarize(directory, capture["duration_ns"] / 1e9)
    data["idle_motion"] = idle_motion.summarize(events)
    data["commit_rate"] = commit_report.summarize(
        events,
        {row["surface_id"]: row["app_id"] for row in data["surfaces"]},
        capture["duration_ns"] / 1e9,
        applied,
        sum(1 for frame in frames if frame.get("presented_ns")),
    )
    extras.annotate_folds(data["extras"], data["commit_rate"])
    data["input_split"] = input_split.summarize(Path(directory), samples, capture)
    data["memory"] = memory.summarize(
        samples, events.get("memory", ()), data["surfaces"], idle_periods=data["idle"]["periods"]
    )
    data["memory"]["idle_budget"] = memory.memory_tree.load(directory)
    data["memory"]["component_heaps"] = memory_components.load(Path(directory))

    data["diagnosis"] = glance.diagnose(
        directory, events, capture, data["session"], samples, frames, data
    )

    for _, analyze in ANALYZERS:
        analyze(directory, events["analyzer_events"], capture, data["session"], sources, frames)

    data["evidence"] = sidecars(directory, capture)

    if capture.get("boot_id"):
        manifest = {
            **{
                key: capture[key]
                for key in ("schema_version", "capture_id", "boot_id", "clock_domain")
            },
            "source": "collector",
            "coverage": sources,
            "records": [{"kind": "frame-finding", "args": row} for row in data["findings"][:12]],
        }
        atomic(
            directory,
            "collector.evidence.json",
            lambda path: path.write_text(json.dumps(manifest, allow_nan=False) + "\n"),
        )

    atomic(directory, "report.md", lambda path: path.write_text(markdown(data)))
    atomic(
        directory,
        "report.json",
        lambda path: path.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n"),
    )

    return data
