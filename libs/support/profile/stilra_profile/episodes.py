"""Split a capture into activity episodes and price each by stage, surface and process."""

from collections import defaultdict
from statistics import mean, pstdev

from .diag_stats import arg, stamp, window_stats

BUCKET_NS = 500_000_000
# Thresholds documented in docs/performance/diagnosis.md#episode-detection.
THRESHOLDS = {
    "typing_keys_per_s": 3,
    "pointer_motion_per_s": 8,
    "cadence_min_hz": 24,
    "cadence_max_cv": 0.35,
    "idle_commits_per_s": 1,
    "idle_frames_per_s": 2,
}


def bucket_features(context, begin, end):
    seconds = (end - begin) / 1e9
    keys = context.window_instants("key-dispatch", begin, end)
    motion = context.window_instants("pointer-dispatch", begin, end)
    buttons = context.window_instants("pointer-button-dispatch", begin, end)
    kb_targets = [arg(e, 0) for e in context.window_instants("key-delivery-surface", begin, end)]
    ptr_targets = [
        arg(e, 0)
        for e in context.window_instants("pointer-delivery-surface", begin, end)
        if not arg(e, 1)
    ]
    grabs = [s for _, s in context.window_spans(begin, end) if s["name"] == "window-grab"]
    commits = defaultdict(list)

    for _, span in context.window_spans(begin, end):
        if span["name"] == "client-commit":
            commits[arg(span, 0)].append(stamp(span))

    return {
        "focus": [arg(e, 2) for e in context.window_instants("focus-change", begin, end)],
        "frames": len(context.window_instants("output-frame", begin, end)) / seconds,
        "keys": len(keys) / seconds,
        "motion": len(motion) / seconds,
        "buttons": [(stamp(e), arg(e, 2) or arg(e, 1)) for e in buttons],
        "kb_targets": kb_targets,
        "ptr_targets": ptr_targets,
        "grab": grabs[0] if grabs else None,
        "commits": commits,
        "commit_rate": sum(map(len, commits.values())) / seconds,
    }


def cadence(times):
    """Return (hz, coefficient of variation) of commit intervals."""
    gaps = [b - a for a, b in zip(times, times[1:]) if b > a]

    if len(gaps) < 4:
        return None

    average = mean(gaps)

    return 1e9 / average, pstdev(gaps) / average


def classify(context, features, previous_target):
    """Return label, detail for one bucket of features."""
    kb, ptr = features["kb_targets"], features["ptr_targets"]
    switches_kb = sum(a != b for a, b in zip([previous_target["kb"], *kb], kb))
    switches_ptr = sum(a != b for a, b in zip([previous_target["ptr"], *ptr], ptr))
    previous_target["kb"] = kb[-1] if kb else previous_target["kb"]
    previous_target["ptr"] = ptr[-1] if ptr else previous_target["ptr"]

    if features["grab"] is not None:
        return ("window resize" if arg(features["grab"], 1) else "window move"), None

    if features["focus"]:
        return "focus switching (" + (
            "pointer" if 1 in features["focus"] else "keyboard"
        ) + ")", None

    if switches_kb >= 1 and features["keys"] >= 1:
        return "focus switching (keyboard)", None

    if switches_ptr >= 2:
        return "focus switching (pointer)", None

    if features["motion"] >= THRESHOLDS["pointer_motion_per_s"]:
        held = bool(features["buttons"]) and features["buttons"][-1][1]

        if held:
            return "window move/resize (inferred: pointer drag)", None

        return "pointer motion", None

    if features["keys"] >= THRESHOLDS["typing_keys_per_s"]:
        return "typing", None

    for surface, times in features["commits"].items():
        row = cadence(times)

        if (
            row
            and row[0] >= THRESHOLDS["cadence_min_hz"]
            and row[1] <= THRESHOLDS["cadence_max_cv"]
        ):
            return "video/game cadence", {"surface": surface, "hz": row[0]}

    if features["commit_rate"] < THRESHOLDS["idle_commits_per_s"] and not features["keys"]:
        if features["frames"] >= THRESHOLDS["idle_frames_per_s"]:
            return "compositor-only redraw", None

        return "idle", None

    return "client activity", None


def detect(context):
    """Return merged episodes: label, begin/end ns, stats, detail."""
    buckets = []
    previous = {"kb": None, "ptr": None}
    begin = context.start

    while begin < context.end:
        end = min(begin + BUCKET_NS, context.end)
        label, detail = classify(context, bucket_features(context, begin, end), previous)
        buckets.append([label, begin, end, detail])
        begin = end

    merged = []

    for label, begin, end, detail in buckets:
        if merged and merged[-1]["label"] == label and merged[-1]["detail"] == detail:
            merged[-1]["end"] = end
        elif (
            merged
            and label.startswith("focus switching")
            and merged[-1]["label"].startswith("focus switching")
        ):
            merged[-1]["end"] = end
        else:
            merged.append({"label": label, "begin": begin, "end": end, "detail": detail})

    for episode in merged:
        episode["stats"] = window_stats(context, episode["begin"], episode["end"])

    return merged


def describe(context, episode):
    """Cost summary of one episode for the report."""
    stats = episode["stats"]
    seconds = stats["seconds"]
    cpu = sum(row["cpu"] for row in stats["stages"].values())
    wait = sum(row["wait"] for row in stats["stages"].values())
    commits = sorted(stats["commits"].items(), key=lambda item: -item[1]["total"])

    return {
        "label": episode["label"],
        "start_s": (episode["begin"] - context.start) / 1e9,
        "duration_s": seconds,
        "main_thread_cpu_percent": 100 * stats["busy_cpu"],
        "frames_per_s": stats["frames"] / seconds,
        "commits_per_s": sum(row["count"] for row in stats["commits"].values()) / seconds,
        "cpu_ms_by_stage": {
            k: round(v["cpu"] / 1e6, 2) for k, v in stats["stages"].items() if v["cpu"]
        },
        "wait_ms_by_stage": {
            k: round(v["wait"] / 1e6, 2) for k, v in stats["stages"].items() if v["wait"]
        },
        "cpu_ms": round(cpu / 1e6, 2),
        "wait_ms": round(wait / 1e6, 2),
        "top_surfaces": [
            {
                **context.identify(surface),
                "commits": row["count"],
                "total_ms": round(row["total"] / 1e6, 2),
                "cpu_percent": round(100 * row["total"] / 1e9 / seconds, 2),
            }
            for surface, row in commits[:5]
        ],
        "detail": episode["detail"],
    }
