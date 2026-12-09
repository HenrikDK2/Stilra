"""Split a capture into seconds with and without user input.

A capture taken while the owner moves the mouse mixes input cost with idle cost, so totals and
episode rows overstate idle. Input seconds are full seconds in which the wm loop woke for an
input device (evdev or fake input tokens, `spanmap.input_token`), read from the per-second
buckets of `wm.wakeups.json`. For the no-input seconds the report shows wm CPU (user and kernel
time from resource samples whose interval lies wholly in such seconds) and loop wakes/s by source.
"""

import json
from itertools import pairwise

from . import spanmap

SECOND = 1_000_000_000


def wm_wakeups(directory):
    for path in sorted(directory.glob("*.wakeups.json")):
        try:
            document = json.loads(path.read_text())
        except (OSError, ValueError):
            continue

        if isinstance(document, dict) and document.get("component") == "wm":
            return document

    return None


def cpu(samples, pid, seconds, ticks):
    """User and kernel CPU % of `pid` over sample intervals inside `seconds`, or None."""
    user = system = observed = 0.0
    rows = [
        (sample["mono_ns"], process)
        for sample in samples
        for process in sample["processes"]
        if process["pid"] == pid
    ]

    for (begin, before), (end, after) in pairwise(rows):
        span = range(begin // SECOND, (end - 1) // SECOND + 1)

        if end <= begin or before["started"] != after["started"] or not set(span) <= seconds:
            continue

        user += (after["utime"] - before["utime"]) / ticks
        system += (after["stime"] - before["stime"]) / ticks
        observed += (end - begin) / SECOND

    if not observed:
        return None

    return {
        "seconds": round(observed, 2),
        "cpu_percent": 100 * (user + system) / observed,
        "user_percent": 100 * user / observed,
        "system_percent": 100 * system / observed,
    }


def rates(document, seconds):
    if not seconds:
        return {"wakes_per_s": 0, "sources": []}

    rows = []

    for source in document.get("sources", ()):
        count = sum(n for second, n in source.get("per_second", ()) if second // SECOND in seconds)

        if count:
            label = spanmap.source_label("wm", source.get("name"), source.get("token"))
            rows.append({"source": label, "per_s": count / len(seconds)})

    rows.sort(key=lambda row: -row["per_s"])

    return {"wakes_per_s": sum(row["per_s"] for row in rows), "sources": rows[:8]}


def summarize(directory, samples, capture):
    document = wm_wakeups(directory)
    begin = capture.get("start_mono_ns", 0)
    end = begin + capture["duration_ns"]
    full = set(range(-(-begin // SECOND), end // SECOND))

    if document is None or not full:
        return {"status": "unavailable", "reason": "no wm wakeup counters"}

    inputs = {
        second // SECOND
        for source in document.get("sources", ())
        if spanmap.input_token(source.get("token") or 0)
        for second, count in source.get("per_second", ())
        if count
    } & full
    quiet = full - inputs
    status = "mixed" if inputs and quiet else "input" if inputs else "no-input"
    ticks, pid = capture.get("clock_ticks") or 100, capture.get("wm_pid")

    return {
        "status": status,
        "samples": bool(samples),
        "seconds": len(full),
        "input_s": len(inputs),
        "no_input_s": len(quiet),
        "no_input": {**rates(document, quiet), "cpu": cpu(samples, pid, quiet, ticks)},
        "input": {**rates(document, inputs), "cpu": cpu(samples, pid, inputs, ticks)},
    }


def side_text(side, samples):
    usage = side["cpu"]
    cpu_text = (
        f"wm CPU {usage['cpu_percent']:.2f}% (user {usage['user_percent']:.2f}% · kernel "
        f"{usage['system_percent']:.2f}%, {usage['seconds']:.1f} s of samples)"
        if usage
        else "wm CPU unavailable ("
        + ("no resource samples in this bundle" if not samples else "no sample interval fits")
        + ")"
    )
    sources = ", ".join(f"{row['source']} {row['per_s']:.1f}/s" for row in side["sources"])

    return f"{cpu_text} · loop wakes {side['wakes_per_s']:.1f}/s" + (
        f": {sources}" if sources else ""
    )


def markdown(split):
    if not split or split["status"] == "unavailable":
        return []

    lines, samples = ["", "## Input and no-input seconds"], split.get("samples")

    if split["status"] != "mixed":
        what = "input in every" if split["status"] == "input" else "no input in any"
        side = split["input" if split["status"] == "input" else "no_input"]
        lines.append(
            f"- {what} one of {split['seconds']} full seconds · {side_text(side, samples)}"
        )
        return lines

    lines.extend(
        [
            f"- Capture mixes input and idle: input-device wakes in {split['input_s']} of "
            f"{split['seconds']} full seconds. Episode, process and wakeup totals include both; "
            "judge idle cost from the no-input row.",
            f"- No input ({split['no_input_s']} s): {side_text(split['no_input'], samples)}",
            f"- Input ({split['input_s']} s): {side_text(split['input'], samples)}",
        ]
    )

    return lines
