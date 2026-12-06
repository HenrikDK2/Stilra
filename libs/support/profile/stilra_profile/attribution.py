"""Attribute timed work from compositor events and presented surface commits."""

from bisect import bisect_right
from collections import defaultdict

from .analysis import distribution


def stamp(event):
    return round(event["ts"] * 1000)


def input_links(events, frames):
    dispatches = {
        stamp(event): event["args"] for event in events["key-dispatch"] if event["args"]["arg2"]
    }
    commits = defaultdict(list)

    for event in events["client-commit"]:
        commits[event["args"]["arg0"]].append(stamp(event))

    for times in commits.values():
        times.sort()

    candidates = {}

    for event in sorted(events["key-delivery-surface"], key=stamp):
        args = event["args"]
        surface, dispatch = args["arg0"], args["arg3"]
        pressed = dispatches.get(dispatch)
        received = commits[surface]
        delivered = stamp(event)
        index = bisect_right(received, delivered)
        deadline = delivered + 250_000_000

        # A Wayland client can commit for reasons unrelated to this press.
        if surface and pressed and index < len(received) and received[index] <= deadline:
            candidates[surface, received[index]] = (dispatch, delivered, pressed)

    links = []

    for frame in frames:
        for surface in frame["surfaces"]:
            receipt = surface["commit_received_ns"]
            candidate = candidates.get((surface["surface_id"], receipt))

            if candidate is None:
                continue

            dispatch, delivered, pressed = candidate
            present = frame["presented_ns"] if surface["commit_to_photon_ns"] is not None else None
            source = pressed["arg3"] or None
            links.append(
                dict(
                    surface_id=surface["surface_id"],
                    output=frame["output"],
                    frame=frame["frame"],
                    key=pressed["arg1"],
                    input_ns=source,
                    dispatch_ns=dispatch,
                    delivery_ns=delivered,
                    commit_ns=receipt,
                    applied_ns=surface["commit_applied_ns"],
                    presented_ns=present,
                )
            )

    return links


def summarize_attribution(events, frames):
    links = input_links(events, frames)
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
        "wake_handler_ns_by_poll_token": {
            str(token): distribution(durations) for token, durations in sorted(wake.items())
        },
        "capture_ns_by_stream": {
            str(stream): {key: distribution(times) for key, times in timing.items()}
            for stream, timing in sorted(capture.items())
        },
    }
