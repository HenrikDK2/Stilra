"""Ranked findings, episodes and missing evidence: the report's "At a glance" layer."""

from collections import defaultdict
from pathlib import Path

from . import episodes as episode_module
from . import spanmap
from .diag_stats import Context, window_stats
from .rule_text import make
from .rules import WINDOW_RULES
from .rules_global import GLOBAL_RULES

DEADLINE_ENTRIES = {
    "compose_over_budget": ("compose",),
    "repaint_timer_late": ("repaint-scheduled",),
    "fence": ("fence",),
    "scanout": ("presentation-feedback",),
}
MIN_EPISODE_NS = 1_000_000_000
# An episode-scoped finding wins over the whole-capture one when it holds this share of the cost.
EPISODE_PREFERENCE = 0.5


def key_of(finding):
    culprit = finding["culprit"]
    return finding["rule"], culprit.get("surface") or culprit.get("pid") or culprit.get("output")


def deadline_findings(data):
    found = []

    for row in data["findings"]:
        if row["kind"] == "deadline":
            names = DEADLINE_ENTRIES.get(row["cause"], ())
            found.append(
                make(
                    "deadline",
                    3,
                    row["count"] * row["score"],
                    row["evidence"],
                    {"count": row["count"], "cause": row["cause"]},
                    {"output": row["output"]},
                    spanmap.entries(*names),
                    cause=row["cause"],
                )
            )

    return found


def process_cpu(context, begin, end):
    """CPU percent of one core per process over [begin, end) from consecutive samples."""
    ticks = context.capture["clock_ticks"]
    totals = defaultdict(float)
    names = {}

    for before, after in zip(context.samples, context.samples[1:]):
        low, high = max(before["mono_ns"], begin), min(after["mono_ns"], end)

        if high <= low:
            continue

        weight = (high - low) / (after["mono_ns"] - before["mono_ns"])
        old = {(p["pid"], p["started"]): p for p in before["processes"]}

        for process in after["processes"]:
            key = process["pid"], process["started"]

            if key in old:
                used = process["utime"] + process["stime"] - old[key]["utime"] - old[key]["stime"]
                totals[key[0]] += max(used, 0) / ticks * weight
                names[key[0]] = process["name"]

    seconds = (end - begin) / 1e9
    rows = [
        {"pid": pid, "name": names[pid], "cpu_percent": round(100 * value / seconds, 1)}
        for pid, value in totals.items()
    ]

    return sorted(rows, key=lambda row: -row["cpu_percent"])[:6]


def select(found):
    groups = defaultdict(list)

    for finding in found:
        groups[key_of(finding)].append(finding)

    chosen = []

    for rows in groups.values():
        best = max(rows, key=lambda row: row["cost_ms"])
        scoped = [row for row in rows if row["episode"]]

        if scoped:
            local = max(scoped, key=lambda row: row["cost_ms"])

            if local["cost_ms"] >= EPISODE_PREFERENCE * best["cost_ms"]:
                best = local

        chosen.append(best)

    return sorted(chosen, key=lambda row: (-row["tier"], -row["cost_ms"]))


def missing(context, data, directory):
    rows = []
    names = set(context.instants) | {span["name"] for span in context.spans}

    if not context.spans:
        rows.append(
            ("compositor spans", "start the session with STILRA_PROFILE=1 and capture again")
        )

    if not context.samples:
        rows.append(
            (
                "resource samples: wm vs client CPU split, memory mappings, off-CPU, kernel stacks",
                "samples.jsonl is empty; use `stilra-profile record DURATION` (sampler on) "
                "or a dump from a build with resource history",
            )
        )
    elif not any(p.get("exe") for s in context.samples for p in s["processes"]):
        rows.append(
            ("process exe path", "resource sample field `exe` (not recorded by this capture)")
        )

    for name, why in (
        ("focus-change", "focus episodes are inferred from delivery-surface changes"),
        ("window-grab", "move/resize episodes are inferred from pointer drags"),
        ("frame-paint-area", "overdraw cannot be measured"),
        ("commit-copy", "copy cost is the whole client-commit span, not the copy alone"),
    ):
        if name not in names:
            rows.append(
                (
                    f"trace event `{name}`: {why}",
                    f"needs wm to emit `{name}` ({spanmap.OPTIONAL[name]})",
                )
            )

    # Key on the recorded perf input: the report itself writes stacks.evidence.json
    # later, so testing that file made a re-run report differ from the first.
    if not (Path(directory) / "perf-status.json").exists():
        rows.append(("call stacks for the hot span", "`stilra-profile record --perf DURATION`"))

    if data["overwritten_events"].get("wm.trace.json"):
        rows.append(
            (
                "history before the retained ring tail",
                "raise STILRA_PROFILE_RING_MIB (1-256) or capture sooner after the event",
            )
        )

    frames = data["coverage"]["frames"]

    if frames["status"] != "complete":
        rows.append(
            (
                f"frame evidence {frames['status']} ({frames['reason']})",
                "capture with a presenting output and loss-free ring",
            )
        )

    return [{"missing": what, "capture_flag": flag} for what, flag in rows]


def diagnose(directory, events, capture, session, samples, frames, data):
    context = Context(events.get("diagnosis", []), capture, session, samples, frames)
    found = []
    windows = [
        {
            "begin": context.start,
            "end": context.end,
            "stats": window_stats(context, context.start, context.end),
        }
    ]
    found_episodes = episode_module.detect(context) if context.spans else []

    for window in windows:
        for rule in WINDOW_RULES:
            found.extend(rule(context, window, None))

    for episode in found_episodes:
        if episode["end"] - episode["begin"] >= MIN_EPISODE_NS and episode["label"] != "idle":
            for rule in WINDOW_RULES:
                found.extend(rule(context, episode, episode))

    for rule in GLOBAL_RULES:
        found.extend(rule(context, data, found_episodes))

    found.extend(deadline_findings(data))
    described = []

    for episode in found_episodes:
        row = episode_module.describe(context, episode)
        row["processes"] = (
            process_cpu(context, episode["begin"], episode["end"]) if len(samples) > 1 else None
        )
        described.append(row)

    ranked = select(found)

    for rank, finding in enumerate(ranked, 1):
        finding["rank"] = rank

    return {
        "surfaces": context.identities,
        "findings": ranked,
        "episodes": described,
        "missing_evidence": missing(context, data, directory),
        "stage_legend": {
            "cpu": "main-thread CPU",
            "wait": "asynchronous wait, not CPU (fence, syncobj-wait, repaint-wait)",
        },
    }


def line(finding):
    entry = "; ".join(finding["entries"]) or "none mapped"
    return (
        f"{finding['rank']}. {finding['symptom']}. Entry: {entry}. "
        f"Class: {finding['class']}. Fix: {finding['fix']}"
    )


def markdown(diagnosis):
    lines = ["## At a glance"]
    lines.extend(line(f) for f in diagnosis["findings"][:8])

    if not diagnosis["findings"]:
        lines.append("No waste class crossed its threshold (docs/performance/diagnosis.md).")

    lines.extend(
        [
            "",
            "## Episodes (main-thread CPU % · frames/s · commits/s · CPU ms | wait ms)",
            "CPU ms is main-thread self time; "
            "wait ms (fence, syncobj-wait, repaint-wait) is not CPU.",
        ]
    )

    for row in diagnosis["episodes"][:14]:
        top = row["top_surfaces"][0] if row["top_surfaces"] else None
        who = f" · top {top['label']} {top['cpu_percent']}% core" if top else ""
        procs = ""

        if row["processes"]:
            procs = " · " + ", ".join(
                f"{p['name']} {p['cpu_percent']}%" for p in row["processes"][:3]
            )

        lines.append(
            f"- {row['start_s']:.1f}+{row['duration_s']:.1f} s {row['label']} · "
            f"{row['main_thread_cpu_percent']:.0f}% · {row['frames_per_s']:.0f}/s · "
            f"{row['commits_per_s']:.0f}/s · {row['cpu_ms']:.0f} | {row['wait_ms']:.0f}{who}{procs}"
        )

    lines.extend(["", "## Missing evidence"])
    lines.extend(f"- {r['missing']} → {r['capture_flag']}" for r in diagnosis["missing_evidence"])

    return lines
