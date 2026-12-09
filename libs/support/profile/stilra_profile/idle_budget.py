"""Idle budget: CPU by function and wakeup source, wakeups with arming sites, profiler cost.

Inputs are `*.cpu.json` (raw addresses, module map, source-tagged samples; see
`libs/support/trace/src/profile/cpu.rs`) and `*.wakeups.json`. Every CPU row names a function
and `file:line` when split debug info matching the mapped build-id is available; otherwise the
row says why not. Memory parts of this section belong to the memory report.
"""

import json
from collections import Counter, defaultdict

from . import idle_dispatch, spanmap
from .idle_symbols import resolve

TOP = 20


def thread_name(threads, tid):
    entry = threads.get(str(tid))

    return entry[0] if entry else tid


def thread_cpu(threads):
    """Per-thread CPU seconds (user + system) since thread start, busiest first."""
    rows = [(entry[0], (entry[1] + entry[2]) / 100) for entry in threads.values()]

    return [
        {"thread": name, "cpu_s": seconds}
        for name, seconds in sorted(rows, key=lambda row: -row[1])
        if seconds
    ][:TOP]


FOREIGN = ("/rustc/", "/nix/store/", "/usr/", ".cargo/registry", ".cargo/git")


def is_ours(file):
    """Source in this repository, as opposed to std, dependencies and system libraries."""
    return bool(file) and not any(part in file for part in FOREIGN)


def caller(counts):
    """Nearest in-repo frame above a library function, as `function file:line`."""
    if not counts:
        return None

    function, file, line = counts.most_common(1)[0][0]

    return f"{function} {file}:{line}"


def summarize_cpu(data, names, duration_s, problems):
    """Top functions overall and per wakeup source from one `*.cpu.json`."""
    table = resolve(data, problems) if data["samples"] else {}
    threads = data.get("threads", {})
    sources = defaultdict(
        lambda: {"samples": 0, "self": Counter(), "total": Counter(), "own": defaultdict(Counter)}
    )
    seen = {}

    for _, tid, stack_id, token in data["samples"]:
        if not 0 <= stack_id < len(data["stacks"]):
            continue

        stack = data["stacks"][stack_id]
        label = names.get(token) if token else f"thread {thread_name(threads, tid)} (no dispatch)"
        label = label or spanmap.source_label(data["component"], None, token)
        frames = []

        for depth, address in enumerate(stack):
            frames.extend(table.get(address - 1 if depth else address, [("?", "", 0)]))

        bucket = sources[label]
        bucket["samples"] += 1

        if frames:
            bucket["self"][frames[0]] += 1
            own = next((frame for frame in frames if is_ours(frame[1])), None)

            if own and own != frames[0]:
                bucket["own"][frames[0]][own] += 1

        for frame in set(frames):
            bucket["total"][frame] += 1

        seen[label] = bucket

    def rows(bucket):
        hz = data["hz"] or 1

        return [
            {
                "function": function,
                "file": file,
                "line": line,
                "self_samples": count,
                "self_cpu_s": round(count / hz, 3),
                "total_samples": bucket["total"][(function, file, line)],
                "called_from": caller(bucket["own"].get((function, file, line))),
            }
            for (function, file, line), count in bucket["self"].most_common(TOP)
        ]

    ordered = sorted(seen.items(), key=lambda item: -item[1]["samples"])
    overall = {"samples": 0, "self": Counter(), "total": Counter(), "own": defaultdict(Counter)}

    for _, bucket in ordered:
        overall["samples"] += bucket["samples"]
        overall["self"].update(bucket["self"])
        overall["total"].update(bucket["total"])

        for frame, callers in bucket["own"].items():
            overall["own"][frame].update(callers)

    hz = data["hz"] or 1

    return {
        "component": data["component"],
        "pid": data["pid"],
        "status": data["status"],
        "hz": data["hz"],
        "samples": overall["samples"],
        "cpu_s": round(overall["samples"] / hz, 3),
        "cpu_percent": round(100 * overall["samples"] / hz / duration_s, 3) if duration_s else None,
        "lost": data["lost"],
        "uncovered_threads": data["uncovered_threads"],
        "thread_cpu": thread_cpu(threads),
        "dropped_rows": data["dropped_rows"],
        "top": rows(overall),
        "by_source": [
            {
                "source": label,
                "samples": bucket["samples"],
                "cpu_s": round(bucket["samples"] / hz, 3),
                "top": rows(bucket)[:10],
            }
            for label, bucket in ordered[:12]
        ],
    }


def summarize_wakeups(path, duration_s):
    data = json.loads(path.read_text())
    timers = defaultdict(list)

    for timer in data.get("timers", []):
        timers[timer["token"]].append(timer)

    sources = []

    for source in data["sources"][:TOP]:
        token = source["token"]
        sources.append(
            {
                "name": spanmap.source_label(data["component"], source["name"], token),
                "per_s": round(source["total"] / duration_s, 2) if duration_s else None,
                "total": source["total"],
                "busy_ms": round(source["busy_ns"] / 1e6, 2),
                "dispatch": idle_dispatch.summarize(source),
                "armed_at": [
                    {
                        "file": timer["file"],
                        "line": timer["line"],
                        "arms": timer["arms"],
                        "min_delay_ms": round(timer["min_delay_ns"] / 1e6, 3),
                    }
                    for timer in timers.get(token, [])[:4]
                ],
            }
        )

    unattached = [timer for token, rows in timers.items() if not token for timer in rows]

    return {
        "component": data["component"],
        "pid": data["pid"],
        "sources": sources,
        "unattached_timers": unattached[:TOP],
        "profiler": data["profiler"],
    }


def source_names(path):
    data = json.loads(path.read_text())

    return data["component"], {
        source["token"]: spanmap.source_label(data["component"], source["name"], source["token"])
        for source in data["sources"]
        if source["token"]
    }


def self_cost(cpu_rows, wakeup_rows, duration_s):
    rows = []

    for wake in wakeup_rows:
        profiler = wake["profiler"]
        sampler = profiler["sampler"]
        cpu = next((row for row in cpu_rows if row["pid"] == wake["pid"]), None)
        drain_ns = cpu["drain_cpu_ns"] if cpu else 0
        window_ns = sampler["elapsed_ns"] or duration_s * 1e9
        rows.append(
            {
                "component": wake["component"],
                "pid": wake["pid"],
                "resource_sampler_cpu_percent": round(100 * sampler["cpu_ns"] / window_ns, 4)
                if window_ns
                else None,
                "cpu_drain_cpu_percent": round(100 * drain_ns / window_ns, 4)
                if window_ns
                else None,
                "ring_bytes_reserved": profiler["ring_bytes_reserved"],
                "ring_bytes_resident": profiler["ring_bytes_resident"],
                "cpu_store_bytes": cpu["store_bytes"] if cpu else None,
            }
        )

    return rows


def summarize(directory, duration_s):
    """The Idle budget data, or None without CPU or wakeup evidence."""
    problems = []
    cpu_files = sorted(directory.glob("*.cpu.json"))
    wake_files = sorted(directory.glob("*.wakeups.json"))

    if not cpu_files and not wake_files:
        return None

    names = {}

    for path in wake_files:
        component, mapping = source_names(path)
        names[component] = mapping

    cpu = []
    raw = []

    for path in cpu_files:
        data = json.loads(path.read_text())
        raw.append(data)
        cpu.append(summarize_cpu(data, names.get(data["component"], {}), duration_s, problems))

    wake = [summarize_wakeups(path, duration_s) for path in wake_files]
    costs = self_cost(raw, wake, duration_s)
    session = None

    try:
        session = json.loads((directory / "session.recording.json").read_text())
    except (OSError, ValueError):
        pass

    return {
        "session": session if session and session.get("enabled") else None,
        "duration_s": duration_s,
        "cpu": cpu,
        "wakeups": wake,
        "profiler_cost": costs,
        "problems": sorted(set(problems))[:10],
    }


def place(row):
    return f"{row['file']}:{row['line']}" if row["file"] else "no line info"


def markdown(budget):
    if not budget:
        return []

    lines = ["", "## Idle budget"]

    for cpu in budget["cpu"]:
        head = f"- {cpu['component']} ({cpu['pid']}) CPU sampler: {cpu['status']}"
        lines.append(head)

        if cpu["thread_cpu"]:
            lines.append(
                "  - thread CPU since start: "
                + ", ".join(
                    f"{row['thread']} {row['cpu_s']:.2f} s" for row in cpu["thread_cpu"][:8]
                )
            )

        if not cpu["samples"]:
            lines.append(f"  - 0 samples in {budget['duration_s']:.1f} s: no thread burned CPU.")
            continue

        lines.append(
            f"  - {cpu['samples']} samples = {cpu['cpu_s']} s CPU"
            f" ({cpu['cpu_percent']}% of one core), lost {cpu['lost']},"
            f" uncovered threads {cpu['uncovered_threads']}"
        )
        lines.extend(
            f"  - {row['self_cpu_s']} s self · {row['total_samples']} total · {row['function']}"
            f" · {place(row)}" + (f" · from {row['called_from']}" if row["called_from"] else "")
            for row in cpu["top"]
        )

        for source in cpu["by_source"]:
            lines.append(f"  - source {source['source']}: {source['cpu_s']} s")
            lines.extend(
                f"    - {row['self_cpu_s']} s · {row['function']} · {place(row)}"
                + (f" · from {row['called_from']}" if row["called_from"] else "")
                for row in source["top"][:5]
            )

    for wake in budget["wakeups"]:
        lines.append(f"- {wake['component']} ({wake['pid']}) wakeups by source")

        for source in wake["sources"]:
            sites = ", ".join(
                f"{site['file']}:{site['line']} ×{site['arms']} (min {site['min_delay_ms']} ms)"
                for site in source["armed_at"]
            )
            lines.append(
                f"  - {source['name']} · {source['per_s']}/s · handlers {source['busy_ms']} ms"
                + (f" · armed at {sites}" if sites else "")
            )
            lines.extend(idle_dispatch.markdown(source["dispatch"]))

    for wake in budget["wakeups"]:
        lines.extend(
            f"- timer armed at {timer['file']}:{timer['line']} ×{timer['arms']}"
            f" (not tied to a polled token, min {timer['min_delay_ns'] / 1e6:.3f} ms)"
            for timer in wake["unattached_timers"]
        )

    lines.extend(
        f"- profiler cost {row['component']} ({row['pid']}): resource sampler "
        f"{row['resource_sampler_cpu_percent']}% + CPU drain "
        f"{row['cpu_drain_cpu_percent']}% of one core; trace rings "
        f"{row['ring_bytes_resident'] / 2**20:.1f} MiB resident of "
        f"{row['ring_bytes_reserved'] / 2**20:.1f} MiB reserved"
        for row in budget["profiler_cost"]
    )
    lines.extend(session_lines(budget.get("session")))
    lines.extend(f"- note: {problem}" for problem in budget["problems"])

    return lines


def session_lines(session):
    """The disk-backed session recording: size, compression and what the cap pruned."""
    if not session:
        return []

    mib = 2**20
    lines = [
        f"- session recording: {session['segments']} segments, "
        f"{session['disk_bytes'] / mib:.1f} of {session['cap_bytes'] / mib:.0f} MiB on disk "
        f"({'zstd' if session['compressed'] else 'uncompressed: libzstd missing'}), "
        f"RAM buffer {session['ram_flush_bytes'] * 4 / mib:.0f} MiB, "
        "files in session-segments/ of this capture"
    ]

    if session["pruned_segments"]:
        lines.append(
            f"  - PRUNED: oldest {session['pruned_segments']} segments "
            f"({session['pruned_bytes'] / mib:.1f} MiB) dropped at the cap; "
            f"nothing before monotonic {session['pruned_before_ns']} ns is recorded "
            "(raise profile-session-max)"
        )

    if session["dropped_blocks"]:
        dropped = session["dropped_samples"]
        lines.append(f"  - {dropped} samples dropped: the disk writer fell behind")

    return lines
