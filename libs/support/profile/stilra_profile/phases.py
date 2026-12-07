"""Summarize guided scenario phases using compositor-clock markers."""

from .analysis import distribution, frame_time

PHASES = (
    "Idle",
    "Move the mouse",
    "Drag a window",
    "Scroll the busiest app",
    "Switch workspaces",
)


def metrics(frames):
    return {
        "frames": len(frames),
        "misses": sum(bool(frame.get("miss_reason")) for frame in frames),
        "timing": distribution(frame_time(frame) or None for frame in frames),
    }


def summarize(markers, frames):
    markers = sorted(markers, key=lambda event: event["ts"])
    result = []

    for marker, end in zip(markers, markers[1:]):
        phase = marker["args"]["arg0"]

        if 1 <= phase <= len(PHASES) and end["args"]["arg0"] == phase + 1:
            begin_ns, end_ns = round(marker["ts"] * 1000), round(end["ts"] * 1000)
            rows = [frame for frame in frames if begin_ns <= frame["frame_ns"] < end_ns]
            result.append({"phase": PHASES[phase - 1], **metrics(rows)})

    return result


def markdown(rows):
    if not rows:
        return []

    return ["", "## Scenario phases", "", *table(rows, "phase", "Phase")]


def table(rows, key, heading):
    lines = [
        f"| {heading} | Frames | Misses | p99 (ms) |",
        "| --- | ---: | ---: | ---: |",
    ]

    for row in rows:
        if row.get("unavailable"):
            lines.append(f"| {row[key]} | unavailable | — | — |")
            continue

        timing = row["timing"]
        p99 = f"{timing['p99'] / 1e6:.2f}" if timing else "—"
        observed = (
            " (partial)"
            if row.get("coverage", {}).get("status") in ("partial", "unavailable")
            else ""
        )
        lines.append(f"| {row[key]}{observed} | {row['frames']} | {row['misses']} | {p99} |")

    return lines
