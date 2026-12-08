"""Thresholds, class names and fix directions shared by the diagnosis rules.

Every threshold is documented in docs/performance/diagnosis.md; the evaluation check enforces it.
"""

THRESHOLDS = {
    "commit_min_count": 20,
    "commit_mean_ns": 500_000,
    "commit_min_core_percent": 2.0,
    "full_damage_share": 0.9,
    "full_damage_min_px": 1_000_000,
    "upload_full_share": 0.5,
    "overdraw_ratio": 4.0,
    "no_change_frame_share": 0.25,
    "no_change_min_frames": 30,
    "callback_over_refresh": 1.25,
    "storm_over_refresh": 1.5,
    "storm_total_per_s": 400,
    "compose_min_core_percent": 8.0,
    "idle_handlers_per_s": 4.0,
    "idle_process_wakeups_per_s": 20.0,
    "duplicate_min_mib": 4.0,
    "process_cpu_core_percent": 10.0,
    "growth_min_mib": 32.0,
    "growth_min_percent": 20.0,
    "growth_min_seconds": 10.0,
    "collector_cpu_percent": 1.0,
    "events_per_s": 50_000,
}

CLASSES = {
    "main-thread-copy": "per-commit CPU copy on the main thread",
    "full-damage": "full-surface damage on every commit",
    "full-upload": "full-surface GPU upload instead of damage upload",
    "overdraw": "overdraw: painted area far above damaged area",
    "no-change-frames": "frames composed with no visible change",
    "idle-wakeups": "idle wakeups",
    "frame-callback-rate": "frame callbacks above refresh rate",
    "commit-storm": "client commit storm",
    "duplicate-copy": "duplicate CPU and GPU copies of one surface",
    "memory-growth": "memory growth",
    "process-cpu": "process CPU hot spot",
    "profiler-overhead": "profiler overhead or evidence loss",
    "compose-cost": "compose CPU cost",
    "deadline": "deadline misses",
}

FIXES = {
    "main-thread-copy": (
        "Copy only damaged rows, move the copy to a worker, or sample the SHM pool in place."
    ),
    "full-damage": (
        "Client reports full-buffer damage; fix its damage or skip damage over an unchanged buffer."
    ),
    "full-upload": "Upload only damaged rectangles; the compositor uploads whole surfaces.",
    "overdraw": "Clip painting to per-output damage and skip layers covered by opaque windows.",
    "no-change-frames": "Do not schedule a repaint when no surface, animation or cursor changed.",
    "idle-wakeups": "Park the named source until it has pending work; disarm finished timers.",
    "frame-callback-rate": "Send frame callbacks once per presented frame, not once per commit.",
    "commit-storm": (
        "Pace client commits by frame callbacks; coalesce replaceable commits in the compositor."
    ),
    "duplicate-copy": "Drop the CPU pixel copy once the Vulkan texture owns the pixels.",
    "memory-growth": "Find the growing owner (see Memory) and bound or evict it.",
    "process-cpu": "Profile the named process (record --perf); the split lists every busy process.",
    "profiler-overhead": (
        "Raise STILRA_PROFILE_RING_MIB or shorten the capture; treat overhead as measurement error."
    ),
    "compose-cost": "Reduce the dominant compose stage listed under numbers.",
    "deadline": "Fix the stage named in the cause.",
}


def make(rule, tier, cost_ms, symptom, numbers, culprit=None, entries=(), episode=None, **extra):
    return {
        "rule": rule,
        "class": CLASSES[rule],
        "tier": tier,
        "cost_ms": round(cost_ms, 2),
        "symptom": symptom,
        "numbers": numbers,
        "culprit": culprit or {},
        "entries": list(entries),
        "fix": FIXES[rule],
        "episode": episode,
        **extra,
    }


def where(episode):
    return episode["label"] if episode else "whole capture"
