"""Idle-budget memory tree: kernel mapping classes → allocator → heap call sites.

Reads `memory.snapshot.json` from the wm dump (smaps classes, allocator totals, sampled heap
call chains, module map) and answers three questions from one profile:

* where does wm resident memory sit (heap, named mappings, memfd, GPU, stacks, libraries)?
* how much of it has no owner (unclassified, bounded at 15% of wm PSS in headless idle)?
* which function and file:line hold the live heap bytes, and how much is retained, not live?
"""

import bisect
import json
import os
import re
import subprocess
from collections import defaultdict
from pathlib import Path

from . import pixel_ledger

UNCLASSIFIED_LIMIT = 0.15
TOP_SITES = 20
FRAMES_SHOWN = 4

# Frames that belong to the allocator machinery rather than to the code that allocated.
ALLOCATOR_FRAMES = re.compile(
    r"^(<?stilra_sys::heap_profile|<?alloc::|<?core::|<?hashbrown::|__rustc::|__rust_|__rg_|"
    r"__rdl_|__libc_|_int_|malloc|calloc|realloc|posix_memalign|aligned_alloc|operator new|"
    r"je_|tcache|sysmalloc)"
)
RUNTIME_PATH = re.compile(r"(^|/)(rustc/|library/(alloc|core|std)/)")


def kib_mib(value):
    return value / 1024


def group(name):
    if name.startswith("heap:"):
        return "Heap (brk + glibc arenas)"

    if name.startswith(("named:", "named-other:")):
        return "Named mappings"

    if name.startswith(("memfd:", "shm:")):
        return "memfd / shm"

    if name.startswith("gpu:"):
        return "GPU / driver mappings"

    if name.startswith("stack:"):
        return "Thread stacks"

    if name.startswith("file:"):
        return "Binary and libraries"

    if name.startswith("kernel:"):
        return "Kernel pages"

    return "Anonymous, unattributed"


def build_id(path):
    try:
        text = subprocess.run(
            ["readelf", "-n", path], capture_output=True, text=True, timeout=10, check=False
        ).stdout
    except (OSError, subprocess.SubprocessError):
        return None

    found = re.search(r"Build ID: ([0-9a-f]+)", text)

    return found.group(1) if found else None


def debug_file(path):
    """Separate debug info by build id (Nix `debug` output, /usr/lib/debug), else the module."""
    identifier = build_id(path)
    roots = [
        *filter(None, os.environ.get("STILRA_DEBUG_DIRS", "").split(":")),
        *filter(None, os.environ.get("NIX_DEBUG_INFO_DIRS", "").split(":")),
        "/usr/lib/debug",
    ]

    if identifier:
        for root in roots:
            candidate = Path(root) / ".build-id" / identifier[:2] / f"{identifier[2:]}.debug"

            if candidate.is_file():
                return str(candidate)

    return path


def symbolize(addresses, modules):
    """Map runtime return addresses to `[(function, file:line), ...]`; offline, best effort."""
    bases = sorted((int(row["base"], 16), int(row["end"], 16), row["path"]) for row in modules)
    starts = [row[0] for row in bases]
    by_module = defaultdict(list)
    names = {}

    for text in addresses:
        address = int(text, 16)
        index = bisect.bisect_right(starts, address) - 1

        if index < 0 or address >= bases[index][1]:
            names[text] = [("?", "?")]
            continue

        base, _, path = bases[index]
        # A return address points after the call; look up the call itself.
        by_module[path].append((text, address - base - 1))
        names[text] = [(f"{Path(path).name}+{address - base:#x}", "?")]

    for path, rows in by_module.items():
        try:
            output = subprocess.run(
                ["addr2line", "-a", "-f", "-C", "-i", "-e", debug_file(path)]
                + [hex(offset) for _, offset in rows],
                capture_output=True,
                text=True,
                timeout=120,
                check=False,
            ).stdout.splitlines()
        except (OSError, subprocess.SubprocessError):
            continue

        resolved = {}
        current = None
        pending = None

        for line in output:
            if line.startswith("0x") and re.fullmatch(r"0x[0-9a-f]+", line):
                current = int(line, 16)
                resolved[current] = []
                pending = None
            elif current is not None and pending is None:
                pending = line
            elif current is not None:
                resolved[current].append((pending, line))
                pending = None

        for text, offset in rows:
            frames = [row for row in resolved.get(offset, ()) if row[0] != "??"]

            if frames:
                names[text] = frames

    return names


def primary(frames):
    """The first frame outside allocator and language-runtime internals."""
    for function, location in frames:
        if not ALLOCATOR_FRAMES.match(function) and not RUNTIME_PATH.search(location):
            return function, location

    return frames[0] if frames else ("?", "?")


def chain(frames, limit):
    useful = [row for row in frames if not ALLOCATOR_FRAMES.match(row[0])]
    return [f"{function} ({location})" for function, location in useful[:limit]]


def heap_sites(snapshot, resolver):
    heap = snapshot.get("heap_sites") or {}
    sites = heap.get("sites", [])
    wanted = sorted({frame for site in sites for frame in site["frames"]})
    names = resolver(wanted, snapshot["kernel"]["modules"]) if wanted else {}
    merged = {}

    for site in sites:
        frames = [row for frame in site["frames"] for row in names.get(frame, [("?", "?")])]
        function, location = primary(frames)
        key = function, location
        row = merged.setdefault(
            key,
            {
                "function": function,
                "location": location,
                "subsystem": site["subsystem"],
                "live_bytes": 0,
                "recent_bytes": 0,
                "samples": 0,
                "oldest_age_s": 0,
                "chains": [],
            },
        )
        row["live_bytes"] += site["live_bytes"]
        row["recent_bytes"] += site["recent_bytes"]
        row["samples"] += site["samples"]
        row["oldest_age_s"] = max(row["oldest_age_s"], site["oldest_age_s"])

        if len(row["chains"]) < 2:
            row["chains"].append(chain(frames, FRAMES_SHOWN))

    ranked = sorted(merged.values(), key=lambda row: -row["live_bytes"])

    return {
        "mean_bytes": heap.get("mean_bytes"),
        "running_s": heap.get("running_s"),
        "live_samples": heap.get("live_samples"),
        "dropped": heap.get("dropped"),
        "enabled": heap.get("enabled"),
        "estimated_live_bytes": heap.get("estimated_live_bytes", 0),
        "by_subsystem": heap.get("by_subsystem", {}),
        "top": ranked[:TOP_SITES],
    }


def tree(snapshot, resolver=symbolize):
    """Build the memory tree from a parsed `memory.snapshot.json`; `None` if it predates it."""
    kernel = snapshot.get("kernel") if snapshot else None

    if not kernel:
        return None

    classes = kernel["classes"]
    rollup = snapshot.get("heap", {})
    total = rollup.get("pss_kib") or sum(row["pss_kib"] for row in classes)
    allocator = snapshot.get("allocator") or {}
    groups = defaultdict(lambda: {"pss_kib": 0, "rss_kib": 0, "children": []})

    for row in classes:
        entry = groups[group(row["class"])]
        entry["pss_kib"] += row["pss_kib"]
        entry["rss_kib"] += row["rss_kib"]
        entry["children"].append(
            {key: row[key] for key in ("class", "mappings", "pss_kib", "rss_kib", "size_kib")}
        )

    for entry in groups.values():
        entry["children"].sort(key=lambda row: -row["pss_kib"])

    # Large mallocs are individual anonymous mappings; the allocator knows their total.
    plain = next((row["pss_kib"] for row in classes if row["class"] == "anon:plain"), 0)
    reserved = next((row["pss_kib"] for row in classes if row["class"] == "anon:reserved"), 0)
    large = min(plain, allocator.get("mapped_bytes", 0) // 1024)
    unclassified = plain - large + reserved
    heap_pss = groups["Heap (brk + glibc arenas)"]["pss_kib"]
    in_use = allocator.get("in_use_bytes", 0) // 1024
    sites = heap_sites(snapshot, resolver)
    sampled = sites["estimated_live_bytes"] // 1024
    live = in_use + allocator.get("mapped_bytes", 0) // 1024

    return {
        "wm_pss_kib": total,
        "wm_pss_anon_kib": rollup.get("pss_anon_kib"),
        "groups": dict(sorted(groups.items(), key=lambda item: -item[1]["pss_kib"])),
        "malloc_large_chunks_kib": large,
        "unclassified_kib": unclassified,
        "unclassified_fraction": unclassified / total if total else None,
        "unclassified_limit": UNCLASSIFIED_LIMIT,
        "top_plain_anon": kernel.get("top_plain_anon", []),
        "allocator": {
            **allocator,
            "heap_pss_kib": heap_pss,
            "retained_kib": max(0, heap_pss - in_use),
            "live_kib": live,
        },
        "heap_sampled_fraction": sampled / live if live else None,
        "gauges": [row for row in snapshot.get("categories", ()) if row.get("bytes")],
        "heap": sites,
        "pixels": pixel_ledger.reconcile(snapshot),
    }


def load(directory):
    try:
        snapshot = json.loads((Path(directory) / "memory.snapshot.json").read_text())
    except (OSError, ValueError):
        return None

    return tree(snapshot)


def mib(kib):
    return f"{kib / 1024:.1f} MiB"


def markdown(data):
    if not data:
        return []

    total = data["wm_pss_kib"]
    lines = [
        "",
        "## Idle budget: memory",
        "",
        f"wm PSS {mib(total)} · anon {mib(data['wm_pss_anon_kib'] or 0)}. Tree: kernel mapping "
        "class → allocator → gauges → heap subsystem → call site.",
    ]

    for name, entry in data["groups"].items():
        share = 100 * entry["pss_kib"] / total if total else 0
        lines.append(f"- {name} · {mib(entry['pss_kib'])} PSS ({share:.0f}%)")

        for child in entry["children"][:6]:
            if child["pss_kib"] >= 256:
                lines.append(
                    f"  - {child['class']} · {mib(child['pss_kib'])} · {child['mappings']} maps"
                )

    fraction = data["unclassified_fraction"]
    verdict = "ok" if fraction is not None and fraction < data["unclassified_limit"] else "OVER"
    lines.extend(
        [
            "",
            f"Unclassified: {mib(data['unclassified_kib'])} "
            f"({100 * (fraction or 0):.1f}% of wm PSS, limit "
            f"{100 * data['unclassified_limit']:.0f}%) · {verdict}",
            f"- Large malloc chunks (mmap): {mib(data['malloc_large_chunks_kib'])}",
        ]
    )
    lines.extend(
        f"- Unattributed anonymous mapping at {row['start']} · {mib(row['pss_kib'])} PSS "
        f"({row['size_kib']} KiB mapped)"
        for row in data["top_plain_anon"][:5]
        if row["pss_kib"] >= 1024
    )

    allocator = data["allocator"]

    if allocator.get("system_bytes") is not None:
        lines.extend(
            [
                "",
                "Retained vs live (glibc, all arenas)",
                f"- Live (malloc in use + mmapped chunks): {mib(allocator['live_kib'])}",
                f"- Held, not live (free lists, arena slack): {mib(allocator['retained_kib'])} "
                f"· releasable by malloc_trim at top of heap "
                f"{mib(allocator.get('releasable_bytes', 0) // 1024)}",
            ]
        )

    if data["gauges"]:
        lines.extend(["", "Gauges (may overlap the classes above)"])
        lines.extend(
            f"- {row['name'].removeprefix('memory:')} · {mib(row['bytes'] // 1024)}"
            + (f" · surface #{row['surface_id']}" if row.get("surface_id") else "")
            for row in sorted(data["gauges"], key=lambda row: -row["bytes"])[:12]
        )

    lines.extend(pixel_ledger.markdown(data.get("pixels")))
    heap = data["heap"]
    lines.extend(["", "Heap by subsystem and call site (sampled)"])

    if not heap.get("enabled") and not heap.get("live_samples"):
        lines.append("- Heap sampler was off for this capture; set STILRA_PROFILE=1 at startup.")
    else:
        covered = data["heap_sampled_fraction"]
        lines.append(
            f"- Sampler ran {heap['running_s']} s at mean {heap['mean_bytes'] // 1024} KiB · "
            f"{heap['live_samples']} live samples · sees {100 * (covered or 0):.0f}% of live heap "
            "(allocations before it started are invisible) · "
            f"{heap['dropped']} dropped"
        )
        lines.extend(
            f"- {name} · {mib(size // 1024)}"
            for name, size in sorted(heap["by_subsystem"].items(), key=lambda item: -item[1])
        )
        lines.append("")
        lines.append("Top call sites by live bytes")

        for row in heap["top"]:
            lines.append(
                f"- {mib(row['live_bytes'] // 1024)} live · {mib(row['recent_bytes'] // 1024)} "
                f"in last 60 s · {row['function']} · {row['location']} · {row['subsystem']}"
            )

            lines.extend(f"  - via {' ← '.join(frames)}" for frames in row["chains"][:1] if frames)

    return lines
