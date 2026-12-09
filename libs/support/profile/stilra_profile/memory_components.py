"""Sampled live heap call sites for every component dump (`*.heap.json`).

Same sampler, module map and symboliser as the wm section of `memory_tree`; one file per process
so panel, notifications, wallpaper, portal and files each show file:line owners of their heap.
"""

import json

from .memory_tree import heap_sites, mib, symbolize

TOP_SITES = 8


def load(directory, resolver=symbolize):
    """One row per component dump, in file-name order; unreadable files are skipped."""
    rows = []

    for path in sorted(directory.glob("*.heap.json")):
        try:
            data = json.loads(path.read_text())
            heap = heap_sites({"heap_sites": data["heap_sites"], "kernel": data}, resolver)
        except (OSError, ValueError, KeyError):
            continue

        rows.append({"component": data.get("component", path.name), "pid": data.get("pid"), **heap})

    return rows


def markdown(rows):
    if not rows:
        return []

    lines = ["", "## Component heap by call site (sampled)"]

    for heap in rows:
        name = f"{heap['component']} ({heap['pid']})"

        if not heap.get("enabled") and not heap.get("live_samples"):
            lines.append(f"- {name} · sampler off")
            continue

        lines.append(
            f"- {name} · {mib(heap['estimated_live_bytes'] // 1024)} sampled live · "
            f"{heap['live_samples']} samples · mean {heap['mean_bytes'] // 1024} KiB · "
            f"{heap['running_s']} s"
        )
        lines.extend(
            f"  - {mib(site['live_bytes'] // 1024)} · {site['function']} · {site['location']}"
            for site in heap["top"][:TOP_SITES]
        )

    return lines
