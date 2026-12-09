"""Idle budget: motion. What one pointer-motion event costs the compositor, per time window.

Inputs are the wm trace instants `pointer-motion`, `motion-cpu` (arg0 thread CPU ns),
`compose-damage` (rects, damaged px, output px; 0 rects = redraw without damage),
`cursor-path` (0 plane, 1 gpu pass, 2 cpu blend) and `cursor-refused` (index into REFUSALS,
mirroring `packages/wm/wm/src/profile/motion.rs`), plus `output-frame` for presented frames.
"""

from collections import Counter

NAMES = ("pointer-motion", "motion-cpu", "compose-damage", "cursor-path", "cursor-refused")
PATHS = ("plane", "gpu-pass", "cpu-blend")
REFUSALS = (
    "no-plane",
    "not-moved",
    "scene-dirty",
    "not-gpu-frame",
    "scanned-out",
    "modeset",
    "variable-refresh",
    "not-vsync",
    "may-tear",
    "plane-hidden",
    "sprite-too-big",
    "software-cursor-forced",
    "capture-blocks",
    "output-color",
    "sdr-output",
    "banner",
    "presented-direct",
    "dma-release-pending",
    "gpu-images-dirty",
)
WINDOW_S = 1.0


def arg(event, index=0):
    value = event.get("args", {}).get(f"arg{index}", 0)

    return value if isinstance(value, int) else 0


def window_row(index, events):
    """One window: rates and per-event ratios; ratios are None without motion."""
    motion = len(events["pointer-motion"])
    cpu = [arg(event) for event in events["motion-cpu"]]
    damage = events["compose-damage"]
    empty = sum(1 for event in damage if arg(event, 0) == 0)
    full = sum(1 for event in damage if arg(event, 2) and arg(event, 1) >= arg(event, 2))
    paths = Counter(PATHS[arg(event)] for event in events["cursor-path"] if arg(event) < 3)
    reasons = Counter(
        REFUSALS[arg(event) - 1]
        for event in events["cursor-refused"]
        if 1 <= arg(event) <= len(REFUSALS)
    )
    composes = len(damage)

    return {
        "window": index,
        "motion_per_s": motion / WINDOW_S,
        "frames": composes,
        "frames_per_motion": composes / motion if motion else None,
        "cpu_us_per_motion": sum(cpu) / len(cpu) / 1000 if cpu else None,
        "redraws_without_damage": empty,
        "full_composes": full,
        "damaged_composes": composes - empty - full,
        "cursor_paths": dict(paths),
        "refusals": dict(reasons),
    }


def summarize(events):
    """Per-window rows over every window that saw motion, plus whole-capture totals."""
    stamps = {name: sorted(events.get(name, ()), key=lambda event: event["ts"]) for name in NAMES}
    firsts = [event["ts"] for rows in stamps.values() for event in rows]

    if not stamps["pointer-motion"]:
        return None

    origin = min(firsts)
    width = WINDOW_S * 1e6
    windows = {}

    for name, rows in stamps.items():
        for event in rows:
            slot = windows.setdefault(int((event["ts"] - origin) // width), {n: [] for n in NAMES})
            slot[name].append(event)

    rows = [window_row(index, slot) for index, slot in sorted(windows.items())]
    rows = [row for row in rows if row["motion_per_s"] or row["frames"]]
    totals = {
        "motion_events": len(stamps["pointer-motion"]),
        "frames": sum(row["frames"] for row in rows),
        "redraws_without_damage": sum(row["redraws_without_damage"] for row in rows),
        "full_composes": sum(row["full_composes"] for row in rows),
        "damaged_composes": sum(row["damaged_composes"] for row in rows),
        "cursor_paths": dict(sum((Counter(row["cursor_paths"]) for row in rows), Counter())),
        "refusals": dict(sum((Counter(row["refusals"]) for row in rows), Counter())),
    }
    cpu = [arg(event) for event in stamps["motion-cpu"]]
    totals["cpu_us_per_motion"] = sum(cpu) / len(cpu) / 1000 if cpu else None

    return {"window_s": WINDOW_S, "windows": rows, "totals": totals}


def number(value, unit=""):
    return "n/a" if value is None else f"{value:.1f}{unit}"


def markdown(data):
    if not data:
        return []

    totals = data["totals"]
    lines = [
        "",
        "## Idle budget: motion",
        f"- {totals['motion_events']} motion events, {totals['frames']} composes"
        f" ({totals['full_composes']} full, {totals['damaged_composes']} damaged-rect,"
        f" {totals['redraws_without_damage']} without damage),"
        f" {number(totals['cpu_us_per_motion'], ' µs')} wm thread CPU per event",
        "- cursor path: "
        + (", ".join(f"{k} {v}" for k, v in sorted(totals["cursor_paths"].items())) or "none"),
        "- cursor-only refused: "
        + (", ".join(f"{k} {v}" for k, v in sorted(totals["refusals"].items())) or "never"),
        "",
        "| window | ev/s | frames/ev | µs CPU/ev | no damage | full | damaged | path | refused |",
        "|---|---|---|---|---|---|---|---|---|",
    ]

    for row in data["windows"]:
        paths = " ".join(f"{k}:{v}" for k, v in sorted(row["cursor_paths"].items())) or "-"
        reasons = " ".join(f"{k}:{v}" for k, v in sorted(row["refusals"].items())) or "-"
        lines.append(
            f"| {row['window']} | {row['motion_per_s']:.0f} | {number(row['frames_per_motion'])}"
            f" | {number(row['cpu_us_per_motion'])} | {row['redraws_without_damage']}"
            f" | {row['full_composes']} | {row['damaged_composes']} | {paths} | {reasons} |"
        )

    return lines
