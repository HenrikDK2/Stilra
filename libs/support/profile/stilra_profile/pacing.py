"""Pacing evidence: demand split, lead choice, GPU slack and cursor-only versus full GPU rate."""

# Gaps above this end a pointer-motion interval.
MOTION_GAP_NS = 100_000_000


def percentile(values, share):
    if not values:
        return None

    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(share * len(ordered)))]


def quantiles(values):
    values = [value for value in values if value is not None]

    if not values:
        return None

    return {"p50": percentile(values, 0.5), "p99": percentile(values, 0.99), "n": len(values)}


def motion_intervals(events):
    """Merge `pointer-motion` instants (every pointer source) into [begin, end) intervals."""
    stamps = sorted(
        round(event["ts"] * 1000)
        for event in events
        if event["name"] == "pointer-motion"
    )
    intervals = []

    for stamp in stamps:
        if intervals and stamp - intervals[-1][1] <= MOTION_GAP_NS:
            intervals[-1][1] = stamp
        else:
            intervals.append([stamp, stamp])

    return [(begin, end) for begin, end in intervals if end > begin]


def rate(count, nanoseconds):
    return count * 1e9 / nanoseconds if nanoseconds else None


def summarize(events, frames, capture):
    duration = capture["duration_ns"]
    rows = [frame for frame in frames if frame.get("presented_ns") is not None]
    demands = [frame for frame in frames if frame.get("demand_gpu_ns") is not None]

    def total(frame):
        return frame["demand_wake_ns"] + frame["demand_compose_ns"] + frame["demand_gpu_ns"]

    margins = []

    for frame in demands:
        deadline, target = frame.get("repaint_deadline_ns"), frame.get("target_vblank_ns")

        if deadline and target:
            margins.append(target - (deadline + total(frame)))

    led = [frame for frame in demands if frame.get("repaint_lead_ns")]
    short = sum(1 for frame in led if total(frame) > frame["repaint_lead_ns"])
    motion = motion_intervals(events)
    motion_ns = sum(end - begin for begin, end in motion)

    def during_motion(frame):
        stamp = frame["presented_ns"]
        return any(begin <= stamp <= end for begin, end in motion)

    full = [frame for frame in rows if not frame.get("cursor_only")]
    cursor = [frame for frame in rows if frame.get("cursor_only")]
    moving = [frame for frame in rows if during_motion(frame)]
    moving_cursor = [frame for frame in moving if frame.get("cursor_only")]

    return {
        "demand": {
            "wake_ns": quantiles(frame["demand_wake_ns"] for frame in demands),
            "compose_ns": quantiles(frame["demand_compose_ns"] for frame in demands),
            "gpu_ns": quantiles(frame["demand_gpu_ns"] for frame in demands),
            "vblank_margin_ns": quantiles(margins),
        },
        "lead": {
            "chosen_ns": quantiles(frame["repaint_lead_ns"] for frame in led),
            "demand_ns": quantiles(total(frame) for frame in led),
            "headroom_ns": quantiles(frame["repaint_lead_ns"] - total(frame) for frame in led),
            "short_frames": short,
            "frames": len(led),
        },
        "gpu_slack_ns": quantiles(frame.get("gpu_slack_ns") for frame in rows),
        "commit_to_flip_ns": quantiles(frame.get("commit_to_flip_ns") for frame in rows),
        "gpu_fps": {
            "full": rate(len(full), duration),
            "cursor_only": rate(len(cursor), duration),
            "full_frames": len(full),
            "cursor_only_frames": len(cursor),
            "pointer_motion_s": motion_ns / 1e9,
            "during_pointer_motion": rate(len(moving), motion_ns),
            "during_motion_full": rate(len(moving) - len(moving_cursor), motion_ns),
            "during_motion_cursor_only": rate(len(moving_cursor), motion_ns),
        },
    }


def span(row, scale=1e6, unit="ms"):
    if row is None:
        return "n/a"

    return f"p50 {row['p50'] / scale:.2f} {unit} · p99 {row['p99'] / scale:.2f} {unit}"


def markdown(data):
    demand, lead, fps = data["demand"], data["lead"], data["gpu_fps"]
    lines = ["", "## Pacing"]
    lines.append(
        f"- Demand · wake {span(demand['wake_ns'])} · compose {span(demand['compose_ns'])} · "
        f"gpu {span(demand['gpu_ns'])} · vblank margin {span(demand['vblank_margin_ns'])}"
    )

    if lead["frames"]:
        lines.append(
            f"- Lead chosen {span(lead['chosen_ns'])} · demand {span(lead['demand_ns'])} · "
            f"headroom {span(lead['headroom_ns'])} · demand over lead in "
            f"{lead['short_frames']}/{lead['frames']} frames"
        )
    else:
        lines.append("- Lead versus demand unavailable: no frame-demand with a lead in this trace.")

    lines.append(
        f"- GPU slack (fence signal to flip) {span(data['gpu_slack_ns'])} · "
        f"commit return to page flip {span(data['commit_to_flip_ns'])}"
    )

    def fps_text(value):
        return "n/a" if value is None else f"{value:.1f}"

    lines.append(
        f"- GPU frames/s · full {fps_text(fps['full'])} ({fps['full_frames']}) · "
        f"cursor-only {fps_text(fps['cursor_only'])} ({fps['cursor_only_frames']}) · "
        f"during pointer motion {fps_text(fps['during_pointer_motion'])} "
        f"(full {fps_text(fps['during_motion_full'])}, "
        f"cursor-only {fps_text(fps['during_motion_cursor_only'])}) "
        f"over {fps['pointer_motion_s']:.2f} s of motion"
    )
    return lines
