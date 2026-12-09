"""Whole-capture rules: idle, redundant frames, memory and profiler overhead."""

from collections import Counter, defaultdict

from . import spanmap
from .diag_stats import arg
from .rule_text import THRESHOLDS, make

MIB = 1 << 20


def idle_wakeups(context, data, episodes):
    found = []

    for episode in episodes:
        stats = episode["stats"]

        if episode["label"] != "idle" or stats["seconds"] < 2:
            continue

        tokens = Counter(
            arg(span, 0)
            for _, span in context.window_spans(episode["begin"], episode["end"])
            if span["name"] == "event-handler" and span["tid"] == context.main_tid
        )
        rate = sum(tokens.values()) / stats["seconds"]

        if rate < THRESHOLDS["idle_handlers_per_s"]:
            continue

        token, count = tokens.most_common(1)[0]
        source = spanmap.token_name(token)
        found.append(
            make(
                "idle-wakeups",
                1,
                stats["busy_ns"] / 1e6,
                f"idle {stats['seconds']:.1f} s: wm main loop woke {rate:.1f}/s, "
                f"{100 * count / sum(tokens.values()):.0f}% from {source} (token {token})",
                {"wakeups_per_s": round(rate, 1), "top_token": token, "source": source},
                {"process": "wm", "source": source},
                [spanmap.TOKENS[token][1].removeprefix(spanmap.WM)]
                if token in spanmap.TOKENS
                else spanmap.entries("event-handler"),
                episode,
            )
        )

    for row in data["idle"]["sources"][:5]:
        if (row["wakeups_per_s"] or 0) >= THRESHOLDS["idle_process_wakeups_per_s"]:
            found.append(
                make(
                    "idle-wakeups",
                    1,
                    0,
                    f"idle gap: {row['name']} ({row['pid']}) wakes {row['wakeups_per_s']:.0f}/s",
                    {"wakeups_per_s": round(row["wakeups_per_s"], 1)},
                    {"process": row["name"], "pid": row["pid"]},
                    [],
                )
            )

    return found


def no_change_frames(context, data, episodes):
    found = []
    last = {}
    same = Counter()
    total = Counter()

    for frame in sorted(context.frames, key=lambda row: row.get("frame_ns") or 0):
        key = tuple(
            sorted((s["surface_id"], s.get("commit_sequence")) for s in frame.get("surfaces", ()))
        )
        output = frame["output"]
        total[output] += 1
        same[output] += last.get(output) == key and bool(key)
        last[output] = key

    for output, count in total.items():
        if (
            count >= THRESHOLDS["no_change_min_frames"]
            and same[output] / count >= THRESHOLDS["no_change_frame_share"]
        ):
            found.append(
                make(
                    "no-change-frames",
                    1,
                    0,
                    f"{output}: {same[output]}/{count} frames presented the same "
                    "surface commits as the frame before",
                    {
                        "frames": count,
                        "unchanged": same[output],
                        "share": round(same[output] / count, 2),
                    },
                    {"output": output},
                    spanmap.entries("repaint-scheduled", "compose"),
                )
            )

    return found


# Per-surface CPU pixel gauges (`profile/memory.rs`); any of them beside a texture duplicates it.
CPU_COPIES = (
    "Surface pixel copy",
    "Surface DMA-BUF fallback image",
    "Surface parked unscaled pixels",
    "Surface CPU reader copy",
)


def duplicate_copy(context, data, episodes):
    rows = defaultdict(dict)

    for row in data["memory"]["owners"]:
        side = "gpu" if row["source"] == "Surface Vulkan texture" else "cpu"

        if row["source"] in CPU_COPIES or side == "gpu":
            sources = rows[row["pid"], row["detail"]]
            sources[side] = sources.get(side, 0) + row["peak"]

    found = []

    for (pid, detail), sources in rows.items():
        if len(sources) == 2 and min(sources.values()) >= THRESHOLDS["duplicate_min_mib"] * MIB:
            found.append(
                make(
                    "duplicate-copy",
                    1,
                    0,
                    f"{detail}: {sources['cpu'] / MIB:.0f} MiB CPU pixel copy and "
                    f"{sources['gpu'] / MIB:.0f} MiB Vulkan texture "
                    "both retained",
                    {"cpu_copy_bytes": sources["cpu"], "gpu_texture_bytes": sources["gpu"]},
                    {"surface": detail, "pid": pid},
                    spanmap.entries("surface-full-upload"),
                )
            )

    return found


# Memory the profiler itself holds while recording: ring pages fault in as events arrive, so a
# process's PSS grows by them. That is recording cost, not a leak; see `profiler-overhead`.
PROFILER_OWN = "Profiler rings resident"


def profiler_own_mib(data, pid):
    """MiB of profiler ring growth of process `pid` over the capture."""
    return (
        sum(
            row["growth"]
            for row in data["memory"]["owners"]
            if row["pid"] == pid and row["source"] == PROFILER_OWN
        )
        / MIB
    )


def memory_growth(context, data, episodes):
    found = []
    series = defaultdict(list)

    for sample in context.samples:
        for process in sample["processes"]:
            if process.get("pss_kib") is not None:
                series[process["pid"], process["name"]].append(
                    (sample["mono_ns"], process["pss_kib"] / 1024)
                )

    for (pid, name), rows in series.items():
        seconds = (rows[-1][0] - rows[0][0]) / 1e9
        own = max(0.0, profiler_own_mib(data, pid))
        total = rows[-1][1] - rows[0][1]
        growth = total - min(own, max(total, 0.0))

        if (
            len(rows) >= 3
            and seconds >= THRESHOLDS["growth_min_seconds"]
            and growth >= THRESHOLDS["growth_min_mib"]
            and 100 * growth / max(rows[0][1], 1) >= THRESHOLDS["growth_min_percent"]
        ):
            found.append(
                make(
                    "memory-growth",
                    1,
                    0,
                    f"{name} ({pid}) PSS grew {growth:.0f} MiB in {seconds:.0f} s "
                    f"({rows[0][1]:.0f} to {rows[-1][1]:.0f} MiB)"
                    + (f", not counting {own:.0f} MiB of profiler rings" if own >= 1 else ""),
                    {
                        "growth_mib": round(growth, 1),
                        "profiler_own_mib": round(own, 1),
                        "seconds": round(seconds, 1),
                    },
                    {"process": name, "pid": pid},
                    [],
                )
            )

    return found


def process_cpu(context, data, episodes):
    """Split CPU across processes from the rolling or timed resource samples."""
    ticks = context.capture["clock_ticks"]
    first, last = {}, {}

    for sample in context.samples:
        for process in sample["processes"]:
            key = process["pid"], process["name"]
            first.setdefault(key, (sample["mono_ns"], process))
            last[key] = sample["mono_ns"], process

    usage = {}

    for key, (begin, before) in first.items():
        end, after = last[key]
        seconds = (end - begin) / 1e9
        spent = after["utime"] + after["stime"] - before["utime"] - before["stime"]

        if seconds >= 2 and spent >= 0:
            usage[key] = 100 * spent / ticks / seconds

    ranked = sorted(usage.items(), key=lambda row: -row[1])
    split = " · ".join(f"{name} {percent:.0f}%" for (_, name), percent in ranked[:5])

    return [
        make(
            "process-cpu",
            1,
            0,
            f"{name} ({pid}) used {percent:.0f}% of a core; split: {split}",
            {
                "core_percent": round(percent, 1),
                "seconds": round((last[pid, name][0] - first[pid, name][0]) / 1e9, 1),
            },
            {"process": name, "pid": pid},
            [],
        )
        for (pid, name), percent in ranked
        if percent >= THRESHOLDS["process_cpu_core_percent"]
    ]


def profiler_overhead(context, data, episodes):
    capture = data["capture"]
    overwritten = data["overwritten_events"].get("wm.trace.json") or 0
    dropped = sum(v for v in data["dropped_events"].values() if isinstance(v, int))
    events = (len(context.spans) + sum(map(len, context.instants.values()))) / max(
        capture["duration_ns"] / 1e9, 1e-9
    )
    cpu = capture.get("collector_cpu_percent") or 0
    reasons = []

    if overwritten:
        reasons.append(f"ring overwrote {overwritten:,} events")

    if dropped:
        reasons.append(f"{dropped:,} events dropped")

    if cpu >= THRESHOLDS["collector_cpu_percent"]:
        reasons.append(f"collector used {cpu:.2f}% of a core")

    if events >= THRESHOLDS["events_per_s"]:
        reasons.append(f"{events:,.0f} retained events/s")

    if not reasons:
        return []

    return [
        make(
            "profiler-overhead",
            0,
            0,
            "profiler: " + ", ".join(reasons),
            {
                "overwritten": overwritten,
                "dropped": dropped,
                "collector_cpu_percent": cpu,
                "events_per_s": round(events),
            },
            {"process": "profiler"},
            [],
        )
    ]


GLOBAL_RULES = (
    idle_wakeups,
    no_change_frames,
    duplicate_copy,
    memory_growth,
    process_cpu,
    profiler_overhead,
)
