"""Idle budget: thread-CPU time per dispatch of each wakeup source.

Reads the `dispatches`, `no_work_dispatches` and `cpu_*_ns` members of a `*.wakeups.json`
source (`libs/platform/sys/src/event/dispatch_cpu.rs`). A dispatch has no work when it added
no damage and reported none through `event::note_work`.
"""

PERCENTILES = ("p50", "p90", "p99", "p999", "max")


def summarize(source):
    """CPU per dispatch of one wakeup source (µs), or None for files that predate it."""
    if "cpu_ns" not in source:
        return None

    count = source["dispatches"]

    return {
        "dispatches": count,
        "no_work": source["no_work_dispatches"],
        "cpu_ms": round(source["cpu_ns"] / 1e6, 3),
        "mean_us": round(source["cpu_ns"] / count / 1e3, 2) if count else 0,
        **{f"{name}_us": round(source[f"cpu_{name}_ns"] / 1e3, 2) for name in PERCENTILES},
    }


def markdown(cost):
    """Report lines for `summarize` output; empty when the source never ran a handler."""
    if not cost or not cost["dispatches"]:
        return []

    return [
        f"    - CPU per dispatch: {cost['cpu_ms']} ms over {cost['dispatches']}"
        f" (mean {cost['mean_us']} µs, p50 {cost['p50_us']}, p90 {cost['p90_us']},"
        f" p99 {cost['p99_us']}, p99.9 {cost['p999_us']}, max {cost['max_us']} µs);"
        f" {cost['no_work']} with no work"
    ]
