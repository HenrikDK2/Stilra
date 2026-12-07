"""Offline stack window indexing and exclusive CPU sample attribution."""

from bisect import bisect_left, bisect_right
from collections import Counter, defaultdict


IDENTITY = ("pid", "process_start_ticks")
THREAD = (*IDENTITY, "tid", "thread_start_ticks")
WINDOWS = {"stack-frame-window", "stack-input-window"}


def key(record, fields):
    return tuple(record.get(field) for field in fields)


def stack_names(record):
    return tuple(frame["function"] for frame in record["args"].get("frames", [])) or ("[unknown]",)


def valid_span(record):
    return (
        type(record.get("timestamp_ns")) is int
        and type(record.get("duration_ns")) is int
        and record["duration_ns"] > 0
    )


def end(record):
    return record["timestamp_ns"] + record.get("duration_ns", 0)


def ranked(weights):
    return [{"frames": list(stack), "weight": weight} for stack, weight in weights.most_common()]


class StackIndex:
    def __init__(self, records):
        groups = defaultdict(list)

        for record in records:
            if record["kind"] in ("stack-cpu", "stack-off_cpu"):
                groups[key(record, THREAD), record["kind"]].append(record)

        self.threads = defaultdict(list)

        for (thread, kind), rows in groups.items():
            rows.sort(key=end)
            self.threads[thread[:2]].append((thread, kind, [end(row) for row in rows], rows))

    def matches(self, window):
        if None in key(window, IDENTITY):
            return

        participants = [window, *window["args"].get("participants", [])]
        start = window["timestamp_ns"]
        finish = end(window)

        for participant in participants:
            for thread, kind, ends, rows in self.threads[key(participant, IDENTITY)]:
                if participant.get("tid") is not None and thread[2:] != key(
                    participant, THREAD[2:]
                ):
                    continue

                first = (
                    bisect_left(ends, start) if kind == "stack-cpu" else bisect_right(ends, start)
                )

                for index in range(first, len(rows)):
                    record = rows[index]

                    if record["timestamp_ns"] >= finish:
                        break

                    yield record


def graphs(records, evidence):
    index = StackIndex(records)
    graph_rows = []
    causes = defaultdict(Counter)
    cause_overlap = defaultdict(list)

    for window in evidence:
        if window.get("kind") not in WINDOWS or not valid_span(window):
            continue

        weights = defaultdict(Counter)
        seen = set()
        cause = window.get("args", {}).get("cause")

        for record in index.matches(window):
            identity = id(record)

            if identity in seen:
                continue

            seen.add(identity)
            thread = key(record, THREAD)
            kind = record["kind"]
            frames = stack_names(record)
            weight = (
                1
                if kind == "stack-cpu"
                else (
                    min(end(window), end(record))
                    - max(window["timestamp_ns"], record["timestamp_ns"])
                )
            )
            group = (*thread, record["args"]["component"], kind)
            weights[group][frames] += weight

            if cause:
                cause_overlap[cause, group, frames, identity].append(
                    (
                        max(window["timestamp_ns"], record["timestamp_ns"]),
                        min(end(window), end(record)),
                    )
                )

        graph_rows.append(
            {
                "window": window,
                "threads": [graph(group, weights) for group, weights in weights.items()],
            }
        )

    for (cause, group, frames, _), intervals in cause_overlap.items():
        weight = 1 if group[-1] == "stack-cpu" else union_duration(intervals)
        causes[cause, group][frames] += weight

    return graph_rows, [
        {"cause": cause, **graph(group, weights)} for (cause, group), weights in causes.items()
    ]


def union_duration(intervals):
    duration = 0
    boundary = 0

    for start, finish in sorted(intervals):
        duration += max(0, finish - max(start, boundary))
        boundary = max(finish, boundary)

    return duration


def graph(group, weights):
    return {
        **dict(zip((*THREAD, "component", "kind"), group)),
        "unit": "samples" if group[-1] == "stack-cpu" else "ns",
        "stacks": ranked(weights),
    }


def exclusive_spans(records, evidence):
    """Assign each CPU sample to one innermost known span or leave it unattributed."""
    partitions = defaultdict(list)
    by_thread = defaultdict(list)
    coverage = defaultdict(Counter)

    for span in evidence:
        thread = key(span, THREAD)

        if (
            span["kind"] not in WINDOWS
            and span.get("uncertainty_ns") == 0
            and valid_span(span)
            and None not in thread
        ):
            partitions[thread].append(span)

    for record in records:
        if record["kind"] == "stack-cpu":
            by_thread[key(record, THREAD)].append(record)

    for thread, samples in by_thread.items():
        spans = sorted(partitions[thread], key=lambda row: row["timestamp_ns"])
        starts = [span["timestamp_ns"] for span in spans]
        active = []
        cursor = 0

        for sample in sorted(samples, key=lambda row: row["timestamp_ns"]):
            timestamp = sample["timestamp_ns"]
            stop = bisect_right(starts, timestamp, lo=cursor)
            active.extend(spans[cursor:stop])
            cursor = stop
            active = [span for span in active if timestamp < end(span)]
            kind = exclusive_kind(active)
            coverage[thread, kind]["samples"] += 1
            coverage[thread, kind]["estimated_cpu_ns"] += sample["args"]["period_ns"]

    return [
        {**dict(zip(THREAD, thread)), "exclusive_span_kind": kind, **metrics}
        for (thread, kind), metrics in coverage.items()
    ]


def exclusive_kind(active):
    if not active:
        return None

    winner = min(active, key=lambda row: row["duration_ns"])

    if any(
        outer is not winner
        and (
            outer["timestamp_ns"] > winner["timestamp_ns"]
            or end(winner) > end(outer)
            or outer["duration_ns"] == winner["duration_ns"]
        )
        for outer in active
    ):
        return None

    return winner["kind"]
