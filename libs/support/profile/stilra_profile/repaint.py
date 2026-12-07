"""Reconstruct repaint evidence from the compositor's monotonic trace."""

from bisect import bisect_left
from collections import defaultdict

from .gpu_clients import buffer_info

WORK = {
    "event-handler": "event-dispatch",
    "commit-schedule": "commit-schedule",
    "prepare-draw": "prepare-draw",
    "surface-resample": "cpu-scale",
    "surface-readback": "readback",
    "syncobj-wait": "fence-wait",
}


def stamp(event):
    return round(event["ts"] * 1000)


def end(event):
    return stamp(event) + round(event["dur"] * 1000)


def evidence(events, frames):
    work = [event for event in events if event["name"] in WORK and event["ph"] == "X"]
    work.sort(key=end)
    ends = [end(event) for event in work]

    for frame in frames:
        cause = frame.get("primary_cause")

        if cause not in ("unobserved", "deadline-plan"):
            continue

        deadline = frame.get("repaint_deadline_ns")
        planned = frame.get("target_vblank_ns")
        presented = frame.get("presented_ns")
        missed = frame.get("missed_vblank")
        wake = frame.get("compose_start_ns") or frame.get("repaint_wake_ns")
        start = deadline if missed else frame.get("last_commit_received_ns")
        stop = wake or frame["frame_ns"]
        span = blocking_work(work, ends, start, stop)

        if span:
            if cause != "unobserved":
                frame["contributing_causes"] = list(
                    dict.fromkeys([cause, *frame.get("contributing_causes", ())])
                )

            frame["primary_cause"], frame["cause_span_ns"] = span
        elif cause == "unobserved" and not missed and frame.get("stale_content"):
            frame["primary_cause"] = "stale-content"
            frame["cause_span_ns"] = frame.get("content_age_ns", 0)
        elif cause == "unobserved" and missed and planned and presented:
            submitted = max(
                (
                    row["end_ns"]
                    for row in frame.get("kms_atomic", ())
                    if not row["test_only"] and row["result"] == "ok"
                ),
                default=None,
            )
            gpu_done = frame.get("gpu_done_ns")

            if submitted and submitted > planned:
                frame["primary_cause"] = "kms-submit-late"
                frame["cause_span_ns"] = submitted - planned
            elif submitted and gpu_done and gpu_done <= planned:
                frame["primary_cause"] = "presentation-slip"
                frame["cause_span_ns"] = presented - submitted


def blocking_work(work, ends, start, stop):
    if start is None or stop <= start:
        return None

    by_kind = {}

    for index in range(bisect_left(ends, start), bisect_left(ends, stop + 1)):
        event = work[index]
        kind = WORK[event["name"]]
        overlap = ends[index] - max(start, stamp(event))

        if overlap > by_kind.get(kind, 0):
            by_kind[kind] = overlap

    specific = {name: ns for name, ns in by_kind.items() if name != "event-dispatch"}
    candidates = specific or by_kind

    if candidates:
        kind, duration = max(candidates.items(), key=lambda row: row[1])

        # A tiny event near a deadline is insufficient evidence of the blocking work.
        if duration >= (stop - start) / 2:
            return kind, duration

    return None


def surface_paths(events):
    buffers = {}
    readbacks = set()
    longest = {}

    for event in events:
        name, args = event["name"], event["args"]
        surface = args.get("arg0")

        if name == "surface-applied":
            readbacks.discard(surface)
        elif name == "surface-buffer":
            buffers[surface] = buffer_info(args)
        elif name in ("surface-resample", "surface-readback") and event["ph"] == "X":
            buffer = buffers.get(surface, {})

            if name == "surface-readback":
                readbacks.add(surface)
                path = "readback"
                reason = "no CPU mapping" if args["arg3"] == 1 else "host-copy import"

                if args["arg1"]:
                    buffer = {
                        "format": args["arg1"].to_bytes(4, "little").decode("ascii", "replace"),
                        "modifier": args["arg2"],
                    }
            else:
                path = "readback+cpu-scale" if surface in readbacks else "cpu-scale"
                reason = "CPU resample to physical placement"

            duration = end(event) - stamp(event)

            if duration > longest.get(name, {}).get("duration_ns", 0):
                longest[name] = {
                    "path": path,
                    "surface": surface,
                    "reason": reason,
                    "format": buffer.get("format"),
                    "modifier": buffer.get("modifier"),
                    "duration_ns": duration,
                }

    return list(longest.values())


def cadence(events, frames, capture, session, samples, losses):
    duration = capture["duration_ns"]
    start = capture.get("start_mono_ns")

    if start is None and samples:
        start = samples[0]["mono_ns"]

    stop = start + duration if start is not None else None
    waits = defaultdict(int)
    first = next(
        (
            stamp(event)
            for event in events
            if event["name"]
            in (
                "event-handler",
                "repaint-wait",
            )
        ),
        None,
    )
    window = max(0, stop - max(first, start)) if losses and first and stop else None

    for event in events:
        if event["name"] != "repaint-wait":
            continue

        begin = max(start, stamp(event)) if start is not None else stamp(event)
        finish = min(stop, end(event)) if stop is not None else end(event)
        waits[event["args"]["arg0"]] += max(0, finish - begin)

    rates = []

    for output in session.get("outputs", []):
        name = output["name"]
        presented = {
            frame["presented_ns"]
            for frame in frames
            if frame["output"] == name
            and frame.get("presented_ns") is not None
            and (start is None or start <= frame["presented_ns"] <= stop)
        }
        rates.append(
            {
                "output": name,
                "presented": len(presented),
                "hz": len(presented) * 1e9 / duration if duration else 0,
                "refresh_hz": output["refresh_mhz"] / 1000,
                "retained_hz": sum(t >= first for t in presented) * 1e9 / window
                if window
                else None,
            }
        )

    return {
        "rates": rates,
        "retained_tail_ns": window,
        "wait_ns": dict(no_repaint=waits[1], flip_pending=waits[2], paced=waits[3])
        if any(waits.get(state) for state in (1, 2, 3))
        else None,
    }


def markdown(data, paths):
    lines = ["", "## Presentation cadence"]

    for row in data["rates"]:
        text = f"- {row['output']} · {row['presented']} observed presents · "
        text += f"{row['hz']:.2f} frames/s over capture · {row['refresh_hz']:.2f} Hz refresh"

        if row["retained_hz"] is not None:
            text += f" · {row['retained_hz']:.2f} frames/s in retained tail"

        lines.append(text)

    if data["retained_tail_ns"] is not None:
        tail_seconds = data["retained_tail_ns"] / 1e9
        lines.append(f"- Retained main-loop tail after overwrite · {tail_seconds:.2f} s")

    if waits := data["wait_ns"]:
        lines.append(
            f"- No repaint request {waits['no_repaint'] / 1e9:.3f} s · "
            f"blocked on pending flip/vblank {waits['flip_pending'] / 1e9:.3f} s · "
            f"waiting for repaint timer {waits['paced'] / 1e9:.3f} s"
        )
    else:
        lines.append("- No-repaint and blocked time unavailable in this trace.")

    for row in paths:
        modifier = f"{row['modifier']:#018x}" if row["modifier"] is not None else "unknown"
        lines.append(
            f"- {row['duration_ns'] / 1e6:.2f} ms {row['path']} for surface {row['surface']} · "
            f"format {row['format'] or 'unknown'} · modifier {modifier} · {row['reason']}"
        )

    return lines
