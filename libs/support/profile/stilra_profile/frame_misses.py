"""Counts and timing distributions for compositor frame attribution."""

from collections import Counter, defaultdict

from .analysis import distribution

CAUSE_STAGES = {
    "input-dispatch": {"input dispatch delay"},
    "client-late": {"client deadline overrun"},
    "buffer-not-ready": {"buffer readiness wait"},
    "wm-cpu": {"compose CPU"},
    "gpu": {"GPU submit to done", "GPU vblank overrun"},
    "kms-commit": {"KMS commit", "KMS test"},
    "scheduling": {"runnable off CPU"},
    "deadline-plan": {"repaint wake delay"},
    "unobserved": {"vblank overrun"},
    "idle": set(),
}


def intervals(frame):
    if frame.get("cause_span_ns") is not None:
        yield frame["primary_cause"], frame["cause_span_ns"]

    pairs = {
        "input to flip": ("input_arrival_ns", "presented_ns"),
        "repaint wake delay": ("repaint_deadline_ns", "repaint_wake_ns"),
        "compose CPU": ("compose_start_ns", "compose_end_ns"),
        "GPU submit to done": ("gpu_submit_ns", "gpu_done_ns"),
        "flip event delivery": ("presented_ns", "page_flip_event_ns"),
        "vblank overrun": ("planned_vblank_ns", "presented_ns"),
        "commit apply span": ("first_commit_applied_ns", "last_commit_applied_ns"),
        "client deadline overrun": ("target_vblank_ns", "last_commit_received_ns"),
        "buffer readiness wait": ("last_commit_received_ns", "buffer_ready_ns"),
        "GPU vblank overrun": ("planned_vblank_ns", "gpu_done_ns"),
    }

    for label, (start, end) in pairs.items():
        if frame.get(start) is not None and frame.get(end) is not None:
            yield label, max(0, frame[end] - frame[start])

    for attempt in frame.get("kms_atomic", ()):
        stage = "KMS test" if attempt["test_only"] else "KMS commit"
        yield stage, attempt["end_ns"] - attempt["start_ns"]

    if frame.get("scheduler_delay_ns") is not None:
        yield "runnable off CPU", frame["scheduler_delay_ns"]

    if frame.get("input_dispatch_delay_ns") is not None:
        yield "input dispatch delay", frame["input_dispatch_delay_ns"]


def summary(frames):
    outputs = defaultdict(list)

    for frame in frames:
        outputs[frame["output"]].append(frame)

    return {name: output(rows) for name, rows in outputs.items()}


def output(frames):
    durations = defaultdict(list)
    causes = Counter(frame["primary_cause"] for frame in frames if frame.get("primary_cause"))
    vblank_causes = Counter(
        frame.get("primary_cause") for frame in frames if frame.get("missed_vblank")
    )
    missed = sum(causes.values())
    surfaces = defaultdict(Counter)
    spans = defaultdict(list)

    for frame in frames:
        cause = frame.get("primary_cause")

        for stage, elapsed in intervals(frame):
            durations[stage].append(elapsed)

            if cause and stage in CAUSE_STAGES.get(cause, {cause}):
                spans[cause].append((elapsed, stage, frame["frame"]))

        if cause and frame.get("oldest_surface_id") is not None:
            surfaces[cause][frame["oldest_surface_id"]] += 1

    return {
        "frames": len(frames),
        "attributed_frames": missed,
        "missed_vblanks": sum(bool(frame.get("missed_vblank")) for frame in frames),
        "presentation_basis": dict(
            Counter(frame.get("presentation_basis", "unavailable") for frame in frames)
        ),
        "kms_present_modes": [
            {"mode": dict(mode), "frames": count}
            for mode, count in Counter(
                tuple(sorted(row["kms_present_mode"].items()))
                for row in frames
                if row.get("kms_present_mode") is not None
            ).items()
        ],
        "wm_cpus": sorted({row["wm_cpu"] for row in frames if row.get("wm_cpu") is not None}),
        "wm_scheduler_policies": sorted(
            {
                row["wm_scheduler_policy"]
                for row in frames
                if row.get("wm_scheduler_policy") is not None
            }
        ),
        "wm_latency_grants": sorted(
            {row["wm_latency_grant"] for row in frames if row.get("wm_latency_grant")}
        ),
        "causes": [
            {
                "cause": cause,
                "count": count,
                "missed_vblanks": vblank_causes[cause],
                "share": count / missed,
                "surfaces": surfaces[cause].most_common(3),
                "spans": sorted(spans[cause], reverse=True)[:3],
            }
            for cause, count in sorted(causes.items(), key=lambda row: (-row[1], row[0]))
        ],
        "stages_ns": {key: distribution(values) for key, values in sorted(durations.items())},
    }


def markdown(outputs):
    lines = ["", "## Why frames missed"]

    for name, row in outputs.items():
        lines.extend(
            [
                "",
                f"### {name}",
                "",
                f"{row['missed_vblanks']} missed vblanks across {row['frames']} frames.",
                f"WM CPU IDs {row['wm_cpus']}. "
                f"Linux scheduler policies {row['wm_scheduler_policies']} (2 = SCHED_RR).",
                f"WM latency grants {', '.join(row['wm_latency_grants']) or 'unknown'}.",
            ]
        )

        if row["causes"]:
            lines.extend(
                [
                    "",
                    "| Primary cause | Count | Vblank misses | Share | Oldest surfaces (frames) "
                    "| Longest spans (frame) |",
                    "|---|---:|---:|---:|---|---|",
                ]
            )

        for cause in row["causes"]:
            surfaces = ", ".join(f"{surface} ({count})" for surface, count in cause["surfaces"])
            spans = ", ".join(
                f"{stage} {ns / 1e6:.2f} ms ({frame})" for ns, stage, frame in cause["spans"]
            )
            lines.append(
                f"| {cause['cause']} | {cause['count']} | {cause['missed_vblanks']} | "
                f"{cause['share']:.1%} | {surfaces} | {spans} |"
            )

        if row["stages_ns"]:
            lines.extend(
                [
                    "",
                    "| Stage | Count | p50 ms | p99 ms | Max ms |",
                    "|---|---:|---:|---:|---:|",
                ]
            )

        for stage, values in row["stages_ns"].items():
            percentiles = " | ".join(f"{values[key] / 1e6:.3f}" for key in ("p50", "p99", "max"))
            lines.append(f"| {stage} | {values['samples']} | {percentiles} |")

    return lines
