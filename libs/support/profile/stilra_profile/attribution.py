"""Attribute timed work from compositor events and presented surface commits."""

from bisect import bisect_right
from collections import Counter, defaultdict
import json

from .analysis import distribution, generations
from .contract import CLOCK_DOMAIN, SCHEMA_VERSION, complete


RESPONSE_NS = 250_000_000
INPUT_KINDS = {
    "key-dispatch": "key",
    "pointer-button-dispatch": "button",
    "pointer-dispatch": "motion",
}
INPUT_STAGES = {
    "input_to_dispatch_ns": ("input_ns", "dispatch_ns"),
    "dispatch_to_delivery_ns": ("dispatch_ns", "delivery_ns"),
    "delivery_to_commit_ns": ("delivery_ns", "commit_ns"),
    "commit_to_ready_ns": ("commit_ns", "ready_ns"),
    "commit_to_apply_ns": ("commit_ns", "applied_ns"),
    "apply_to_present_ns": ("applied_ns", "presented_ns"),
    "dispatch_to_present_ns": ("dispatch_ns", "presented_ns"),
    "input_to_present_ns": ("input_ns", "presented_ns"),
}


def stamp(event):
    return round(event["ts"] * 1000)


def commit_index(events):
    commits = defaultdict(set)
    applied = {}
    ready = {}

    for event in events.get("client-commit", ()):
        commits[event["args"]["arg0"]].add(stamp(event))

    for event in events.get("surface-applied", ()):
        args = event["args"]

        if args["arg2"]:
            applied[args["arg0"], args["arg2"]] = stamp(event)

    for event in events.get("buffer-ready", ()):
        args = event["args"]
        identity = (args["arg0"], args["arg1"])
        ready[identity] = max(stamp(event), ready.get(identity, 0))

    return {surface: sorted(times) for surface, times in commits.items()}, applied, ready


def presented_commits(frames):
    presented = {}

    for frame in frames:
        for surface in frame["surfaces"]:
            receipt = surface["commit_received_ns"]
            time = frame.get("presented_ns") or frame.get("composited_ns")

            if receipt is None:
                continue

            applied = surface["commit_applied_ns"]
            identity = (surface["surface_id"], receipt)

            if applied is None or (time is not None and time < applied):
                continue

            old_time = presented.get(identity, (None,))[0]

            if old_time is not None and (time is None or time >= old_time):
                continue

            presented[identity] = (time, frame, surface)

    return presented


def dispatch_rows(events, coverage):
    rows = {}

    for name, kind in INPUT_KINDS.items():
        for event in events.get(name, ()):
            args = event["args"]

            if not (args["arg1"] if kind == "motion" else args["arg2"]):
                continue

            dispatch = stamp(event)
            rows[dispatch] = dict(
                input_id=dispatch,
                kind=kind,
                key=args["arg1"] if kind != "motion" else None,
                input_ns=(args["arg3"] or None) if kind == "key" else None,
                dispatch_ns=dispatch,
                surface_id=None,
                delivery_ns=None,
                commit_ns=None,
                applied_ns=None,
                ready_ns=None,
                presented_ns=None,
                status=absent(
                    coverage, dispatch, dispatch + RESPONSE_NS, ("input",), "no-client-delivery"
                ),
            )

    return rows


def input_links(events, frames, coverage=None):
    rows = dispatch_rows(events, coverage)
    commits, applied, ready = commit_index(events)
    presented = presented_commits(frames)
    candidates = {}
    deliveries = (
        *events.get("key-delivery-surface", ()),
        *events.get("pointer-delivery-surface", ()),
    )

    for event in sorted(deliveries, key=stamp):
        args = event["args"]
        surface, dispatch = args["arg0"], args["arg3"]
        row = rows.get(dispatch)

        if not surface or row is None or row["delivery_ns"] is not None:
            continue

        delivered = stamp(event)
        deadline = delivered + RESPONSE_NS
        received = commits.get(surface, ())
        index = bisect_right(received, delivered)
        row.update(surface_id=surface, delivery_ns=delivered)

        if index == len(received) or received[index] > deadline:
            row["status"] = absent(
                coverage, delivered, deadline, ("input", "commits"), "no-response"
            )
            continue

        identity = (surface, received[index])
        previous = candidates.get(identity)

        if previous is not None:
            previous["status"] = "coalesced-candidate"

        candidates[identity] = row

    for identity, row in candidates.items():
        _, receipt = identity
        row.update(
            commit_ns=receipt, applied_ns=applied.get(identity), ready_ns=ready.get(identity)
        )
        presentation = presented.get(identity)

        if presentation is None:
            row["status"] = absent(
                coverage,
                receipt,
                row["delivery_ns"] + RESPONSE_NS,
                ("presentation",),
                "not-presented",
            )
            continue

        present, frame, surface = presentation
        row.update(
            applied_ns=surface["commit_applied_ns"],
            presented_ns=present,
            app_id=surface.get("app_id"),
            output=frame["output"],
            output_id=surface.get("output_id"),
            frame=frame["frame"],
            target_vblank_ns=frame.get("target_vblank_ns"),
            primary_cause=frame.get("primary_cause"),
            presentation_basis=frame.get("presentation_basis"),
            status=response_status(frame),
        )

    return sorted(rows.values(), key=lambda row: row["dispatch_ns"])


def response_status(frame):
    if frame.get("missed_vblank"):
        return "missed-deadline"

    if frame.get("presented_ns") is not None:
        return "presented"

    return "composited" if frame.get("composited_ns") is not None else "rendered-unconfirmed"


def absent(coverage, start, end, capabilities, status):
    for capability in capabilities:
        window = (coverage or {}).get(capability) or {}
        lower = window.get("start_ns")
        upper = window.get("end_ns")

        if not (
            complete(window)
            and isinstance(lower, int)
            and isinstance(upper, int)
            and lower <= start
            and upper > end
        ):
            return "unknown"

    return status


def input_statistics(rows):
    stages = {}

    for name, (start, end) in INPUT_STAGES.items():
        measured = [
            (row[end] - row[start], row)
            for row in rows
            if row.get(start) is not None and row.get(end) is not None and row[end] >= row[start]
        ]
        timings = distribution(ns for ns, _ in measured) or {
            "samples": 0,
            "p50": None,
            "p95": None,
            "p99": None,
            "max": None,
        }
        outliers = sorted(measured, key=lambda pair: pair[0], reverse=True)[:3]
        stages[name] = {
            **timings,
            "outliers": [dict(row, duration_ns=ns) for ns, row in outliers],
        }

    return {
        "status_counts": dict(Counter(row["status"] for row in rows)),
        "stages": stages,
    }


def analyze_frames(events, frames, *, coverage=None):
    """Reconstruct observed responses. Negative outcomes require complete coverage."""
    links = input_links(events, frames, coverage)
    return {"inputs": links, "generations": generations(events, frames), **input_statistics(links)}


def write_evidence(directory, events, frames, capture, *, coverage=None):
    """Write contract records for captures carrying a known boot and capture ID."""
    if not capture.get("boot_id") or not capture.get("capture_id"):
        return

    process = {
        key: value
        for key, value in (
            ("pid", capture.get("wm_pid", capture.get("pid"))),
            ("process_start_ticks", capture.get("process_start_ticks")),
        )
        if value is not None
    }
    records = [
        {
            "kind": "input-response",
            "timestamp_ns": row["dispatch_ns"],
            "uncertainty_ns": 0,
            **process,
            "input_id": row["input_id"],
            "frame_id": row.get("frame"),
            "output_id": row.get("output_id"),
            "args": row,
        }
        for row in analyze_frames(events, frames, coverage=coverage)["inputs"]
    ]

    for frame in frames:
        if frame.get("presented_ns") is None:
            continue

        for surface in frame.get("surfaces", ()):
            records.append(
                {
                    "kind": "surface-presented",
                    "timestamp_ns": frame["presented_ns"],
                    "uncertainty_ns": 0,
                    **process,
                    "frame_id": frame["frame"],
                    "output_id": surface.get("output_id"),
                    "args": dict(surface, presentation_basis=frame.get("presentation_basis")),
                }
            )

    sidecar = {
        "schema_version": SCHEMA_VERSION,
        "clock_domain": CLOCK_DOMAIN,
        "boot_id": capture["boot_id"],
        "capture_id": capture["capture_id"],
        "source": "frames",
        "coverage": coverage or {},
        "records": records,
    }
    (directory / "frames.evidence.json").write_text(json.dumps(sidecar) + "\n")


def summarize_attribution(events, frames):
    analysis = analyze_frames(events, frames)
    keyboard = [row for row in analysis["inputs"] if row["kind"] == "key"]
    links = [row for row in keyboard if row.get("frame") is not None]
    wake = defaultdict(list)
    capture = defaultdict(lambda: {"copy_ns": [], "worker_ns": []})

    for event in events["event-handler"]:
        if "dur" in event:
            wake[event["args"]["arg0"]].append(round(event["dur"] * 1000))

    for event in events["capture-frame"]:
        args = event["args"]
        stream = capture[args["arg0"]]
        stream["copy_ns"].append(args["arg2"])
        stream["worker_ns"].append(args["arg3"])

    return {
        "keyboard_input": {
            "basis": "inferred from the next same-surface commit within 250 ms of delivery",
            "rendered_candidates": len(links),
            "input_to_dispatch_ns": distribution(
                row["dispatch_ns"] - row["input_ns"]
                for row in links
                if row["input_ns"] is not None and row["input_ns"] <= row["dispatch_ns"]
            ),
            "delivery_to_commit_ns": distribution(
                row["commit_ns"] - row["delivery_ns"] for row in links
            ),
            "dispatch_to_present_ns": distribution(
                row["presented_ns"] - row["dispatch_ns"]
                for row in links
                if row["presented_ns"] is not None
            ),
            "latest_candidates": links[-20:],
        },
        "input_response": {
            "status_counts": analysis["status_counts"],
            "stages": analysis["stages"],
            "latest_misses": [
                row
                for row in analysis["inputs"]
                if row["status"] in ("missed-deadline", "no-response", "not-presented")
            ][-20:],
        },
        "surface_generations": analysis["generations"],
        "wake_handler_ns_by_poll_token": {
            str(token): distribution(durations) for token, durations in sorted(wake.items())
        },
        "capture_ns_by_stream": {
            str(stream): {key: distribution(times) for key, times in timing.items()}
            for stream, timing in sorted(capture.items())
        },
    }
