"""Read the sidecars the rolling recorder writes beside a capture.

Formats are in docs/performance/trace-contract.md: `*.wakeups.json`, `surfaces.identity.json`,
`memory.snapshot.json` and `profiler.json`. Missing files read as unavailable, never zero.
"""

import json

from . import spanmap


def read(path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def wakeups(directory):
    rows = []

    for path in sorted(directory.glob("*.wakeups.json")):
        document = read(path)

        if not isinstance(document, dict):
            continue

        window = document.get("window_s") or 1

        for source in document.get("sources", ()):
            counted = sum(count for _, count in source.get("per_second", ()))
            rows.append(
                {
                    "pid": document.get("pid"),
                    "component": document.get("component"),
                    "source": spanmap.source_label(
                        document.get("component"), source.get("name"), source.get("token")
                    ),
                    "token": source.get("token"),
                    "total": source.get("total"),
                    "per_s": counted / window,
                    "busy_ns": source.get("busy_ns"),
                    "handler_log2_us": source.get("handler_log2_us"),
                }
            )

    return sorted(rows, key=lambda row: -row["per_s"])


def handler_percentile(histogram, fraction):
    """Upper bound in µs of the log2 bucket holding `fraction` of handlers (None if unknown)."""
    total = sum(histogram or ())

    if not total:
        return None

    seen = 0

    for bucket, count in enumerate(histogram):
        seen += count

        if seen >= fraction * total:
            return 0 if bucket == 0 else 1 << bucket


def handler_text(row):
    """Handler time of one wake source: cumulative and p50/p99 from the in-process histogram."""
    histogram = row.get("handler_log2_us")
    p50 = handler_percentile(histogram, 0.5)

    if p50 is None:
        return ""

    p99 = handler_percentile(histogram, 0.99)
    busy = (row.get("busy_ns") or 0) / 1e6

    return f" · handler {busy:.1f} ms total, p50 <{p50} µs, p99 <{p99} µs"


def overhead(directory):
    """Per-process ring and sampler cost from each `*.wakeups.json` `profiler` object."""
    rows = []

    for path in sorted(directory.glob("*.wakeups.json")):
        document = read(path)
        profiler = document.get("profiler") if isinstance(document, dict) else None

        if isinstance(profiler, dict):
            rows.append(
                {"pid": document.get("pid"), "component": document.get("component"), **profiler}
            )

    return rows


def overhead_line(row):
    sampler = row.get("sampler") or {}
    elapsed = sampler.get("elapsed_ns") or 0
    cpu = sampler.get("cpu_ns") or 0
    percent = f"{100 * cpu / elapsed:.3f}%" if elapsed else "n/a"
    heavy_ticks = sampler.get("heavy_ticks") or 0
    ticks = sampler.get("ticks") or 0
    heavy = sampler.get("heavy_cpu_ns", 0) / heavy_ticks / 1e3 if heavy_ticks else None
    light = (
        sampler.get("light_cpu_ns", 0) / (ticks - heavy_ticks) / 1e3
        if ticks > heavy_ticks
        else None
    )
    ticks_text = ", ".join(
        f"{name} {value:.0f} µs/tick"
        for name, value in (("heavy", heavy), ("light", light))
        if value is not None
    )

    return (
        f"- {row['component']} ({row['pid']}) · rings "
        f"{row.get('ring_bytes_reserved')} B reserved / "
        f"{row.get('ring_bytes_resident')} B resident / "
        f"{row.get('ring_bytes_occupied')} B occupied · sampler {sampler.get('hz')} Hz "
        f"{percent} of one core" + (f" ({ticks_text})" if ticks_text else "")
    )


def load(directory):
    snapshot = read(directory / "memory.snapshot.json")
    identity = read(directory / "surfaces.identity.json")

    return {
        "wakeups": wakeups(directory),
        "process_overhead": overhead(directory),
        "surfaces": (identity or {}).get("surfaces", []) if identity else None,
        "memory_snapshot": snapshot,
        "profiler": read(directory / "profiler.json"),
    }


def ring_fill(rings):
    """` (N% of reserved)`: how much of the ring budget this capture used; empty if unknown."""
    used, reserved = rings.get("occupied_bytes"), rings.get("reserved_bytes")
    return f" ({100 * used / reserved:.0f}% of reserved)" if used is not None and reserved else ""


def annotate_folds(data, commit_rate):
    """Name trace tokens a wm source counted under its family (named token, same high 32 bits).

    Builds before the exact-name rule in `stilra_sys::event::wakeups` folded every
    `(1 << 60) + n` GPU token (frame fence, staging idle, retry) into `gpu complete`.
    """
    counted = {row.get("token") for row in data["wakeups"] if row["component"] == "wm"}

    for row in data["wakeups"]:
        token = row.get("token") or 0

        if row["component"] != "wm" or not token or token & 0xFFFF_FFFF:
            continue

        row["folds"] = [
            wake
            for wake in (commit_rate or {}).get("wake_tokens", ())
            if wake["token"] & ~0xFFFF_FFFF == token
            and wake["token"] != token
            and wake["token"] not in counted
        ]


def fold_text(row):
    folds = row.get("folds")

    return (
        " · counter folds "
        + ", ".join(f"{w['source']} ({w['token']}) {w['per_s']:.1f}/s" for w in folds)
        + " by trace event-handler"
        if folds
        else ""
    )


def markdown(data):
    lines = ["", "## Wakeup sources"]
    rows = data["wakeups"][:12]
    lines.extend(
        f"- {row['component']} ({row['pid']}) · {row['source']} · "
        f"{row['per_s']:.1f}/s · {row['total']} total{handler_text(row)}{fold_text(row)}"
        for row in rows
    )

    if not rows:
        lines.append("Wakeup counters unavailable for this capture.")

    surfaces = data["surfaces"]
    lines.extend(["", "## Surface identities"])

    if surfaces is None:
        lines.append("Surface identity unavailable for this capture.")

    lines.extend(
        f"- #{row['id']} · {row.get('app_id') or '—'} · {row.get('role')} · "
        f"{row.get('exe') or '—'} pid {row.get('pid') or '—'}"
        for row in (surfaces or [])[:24]
    )
    snapshot = data["memory_snapshot"]
    lines.extend(["", "## Memory snapshot"])

    if snapshot is None:
        lines.append("Memory snapshot unavailable for this capture.")
    else:
        heap = snapshot.get("heap", {})
        lines.append(
            f"- wm heap · RSS {heap.get('rss_kib')} KiB · anon PSS {heap.get('pss_anon_kib')} KiB"
        )
        duplicated = [row for row in snapshot.get("surfaces", ()) if row.get("duplicated")]
        lines.extend(
            f"- Surface #{row['id']} held {len(row['holders'])}× ({', '.join(row['holders'])}): "
            f"{row['bytes']} B counted in several categories"
            for row in duplicated[:12]
        )

    profiler = data["profiler"]

    if profiler:
        sampler = profiler.get("resource_sampler", {})
        rings = profiler.get("trace_rings", {})
        lines.extend(
            [
                "",
                "## Profiler overhead",
                f"- Resource sampler · {sampler.get('hz')} Hz · "
                f"{sampler.get('cpu_percent')}% of one core"
                f" · {sampler.get('ring_bytes_resident')} B resident",
                f"- Trace rings · {rings.get('reserved_bytes')} B reserved · "
                f"{rings.get('resident_bytes')} B resident · "
                f"{rings.get('occupied_bytes')} B used"
                f"{ring_fill(rings)} · {rings.get('overwritten')} overwritten",
            ]
        )

        if (block := profiler.get("loop_block_ns")) is not None:
            lines.append(f"- Dump blocked the compositor loop {block / 1e6:.3f} ms")

    if rows := data.get("process_overhead"):
        if not profiler:
            lines.extend(["", "## Profiler overhead"])

        lines.append("Per process:")
        lines.extend(overhead_line(row) for row in rows)

    return lines
