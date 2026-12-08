"""Read the sidecars the rolling recorder writes beside a capture.

Formats are in docs/performance/trace-contract.md: `*.wakeups.json`, `surfaces.identity.json`,
`memory.snapshot.json` and `profiler.json`. Missing files read as unavailable, never zero.
"""

import json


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
                    "source": source.get("name") or f"token {source.get('token')}",
                    "total": source.get("total"),
                    "per_s": counted / window,
                }
            )

    return sorted(rows, key=lambda row: -row["per_s"])


def load(directory):
    snapshot = read(directory / "memory.snapshot.json")
    identity = read(directory / "surfaces.identity.json")

    return {
        "wakeups": wakeups(directory),
        "surfaces": (identity or {}).get("surfaces", []) if identity else None,
        "memory_snapshot": snapshot,
        "profiler": read(directory / "profiler.json"),
    }


def markdown(data):
    lines = ["", "## Wakeup sources"]
    rows = data["wakeups"][:12]
    lines.extend(
        f"- {row['component']} ({row['pid']}) · {row['source']} · "
        f"{row['per_s']:.1f}/s · {row['total']} total"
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
                f"{rings.get('overwritten')} overwritten",
            ]
        )

    return lines
