"""Rules for known waste classes. Thresholds are documented in docs/performance/diagnosis.md."""

from . import spanmap
from .diag_stats import arg
from .rule_text import THRESHOLDS, make, where


def main_thread_copy(context, window, episode):
    stats = window["stats"]
    found = []
    refresh = context.refresh_hz()

    for surface, row in stats["commits"].items():
        mean = row["total"] / row["count"]
        core = 100 * row["total"] / 1e9 / stats["seconds"]

        if (
            row["count"] < THRESHOLDS["commit_min_count"]
            or mean < THRESHOLDS["commit_mean_ns"]
            or core < THRESHOLDS["commit_min_core_percent"]
        ):
            continue

        buffer = stats["buffers"].get(surface, {})
        kind = buffer.get("kind", "unknown")
        who = context.identify(surface)
        share = 100 * row["total"] / stats["busy_ns"] if stats["busy_ns"] else None
        names = ["client-commit"] + (["surface-readback"] if kind == "dmabuf" else [])
        numbers = {
            "commits": row["count"],
            "mean_ms": round(mean / 1e6, 2),
            "max_ms": round(row["max"] / 1e6, 2),
            "total_ms": round(row["total"] / 1e6, 1),
            "core_percent": round(core, 1),
            "main_thread_percent": round(100 * stats["busy_cpu"], 1),
            "share_of_main_thread": None if share is None else round(share, 0),
            "buffer": kind,
            "buffer_px": buffer.get("area_px"),
            "mean_damage_px": buffer.get("mean_damage_px"),
            "damage_bytes_per_commit": round(4 * buffer["mean_damage_px"]) if buffer else None,
            "refresh_hz": refresh,
        }
        found.append(
            make(
                "main-thread-copy",
                2,
                row["total"] / 1e6,
                f"{where(episode)} {stats['seconds']:.1f} s: wm main thread "
                f"{100 * stats['busy_cpu']:.0f}% CPU; "
                + (f"{share:.0f}% is " if share is not None else "")
                + f"client-commit {kind.upper()} ingest for {who['label']} "
                f"({mean / 1e6:.2f} ms/commit, {row['count']} commits)",
                numbers,
                who,
                spanmap.entries(*names),
                episode,
            )
        )

    return found


def full_damage(context, window, episode):
    stats = window["stats"]
    found = []

    for surface, buffer in stats["buffers"].items():
        row = stats["commits"].get(surface, {"count": 0, "total": 0})
        quiet = (
            buffer["samples"] < THRESHOLDS["commit_min_count"]
            or buffer["area_px"] < THRESHOLDS["full_damage_min_px"]
            or buffer["full_share"] < THRESHOLDS["full_damage_share"]
        )

        if quiet:
            continue

        who = context.identify(surface)
        found.append(
            make(
                "full-damage",
                2,
                row["total"] / 1e6,
                f"{where(episode)}: {who['label']} damages {100 * buffer['full_share']:.0f}% of "
                f"{buffer['samples']} commits over its whole "
                f"{buffer['area_px'] / 1e6:.1f} Mpx buffer "
                f"({buffer['area_px'] * 4 / 2**20:.0f} MiB per full copy)",
                {**buffer, "commits": row["count"]},
                who,
                spanmap.entries("surface-buffer-geometry", "surface-full-upload"),
                episode,
            )
        )

    for surface, row in stats["uploads"].items():
        if (
            row["count"] >= THRESHOLDS["commit_min_count"]
            and row["full"] / row["count"] >= THRESHOLDS["upload_full_share"]
        ):
            who = context.identify(surface)
            found.append(
                make(
                    "full-upload",
                    2,
                    row["total"] / 1e6,
                    f"{where(episode)}: {who['label']} uploaded in full on "
                    f"{row['full']}/{row['count']} frames",
                    row,
                    who,
                    spanmap.entries("surface-full-upload"),
                    episode,
                )
            )

    return found


def overdraw(context, window, episode):
    rows = context.window_instants("frame-paint-area", window["begin"], window["end"])
    painted = sum(arg(e, 1) for e in rows)
    damaged = sum(arg(e, 2) for e in rows)

    if len(rows) < THRESHOLDS["commit_min_count"] or not damaged:
        return []

    ratio = painted / damaged

    if ratio < THRESHOLDS["overdraw_ratio"]:
        return []

    return [
        make(
            "overdraw",
            2,
            0,
            f"{where(episode)}: painted {painted / 1e6:.1f} Mpx for "
            f"{damaged / 1e6:.1f} Mpx of damage "
            f"({ratio:.1f}x over {len(rows)} frames)",
            {
                "painted_px": painted,
                "damaged_px": damaged,
                "ratio": round(ratio, 2),
                "frames": len(rows),
            },
            None,
            spanmap.entries("damage", "upload"),
            episode,
        )
    ]


def commit_storm(context, window, episode):
    stats = window["stats"]
    refresh = context.refresh_hz()
    total = sum(row["count"] for row in stats["commits"].values()) / stats["seconds"]
    found = []

    for surface, row in stats["commits"].items():
        rate = row["count"] / stats["seconds"]

        if (
            refresh
            and rate >= THRESHOLDS["storm_over_refresh"] * refresh
            and row["count"] >= THRESHOLDS["commit_min_count"]
        ):
            who = context.identify(surface)
            found.append(
                make(
                    "commit-storm",
                    2,
                    row["total"] / 1e6,
                    f"{where(episode)}: {who['label']} commits {rate:.0f}/s "
                    f"on a {refresh:.0f} Hz display",
                    {
                        "commits_per_s": round(rate, 1),
                        "refresh_hz": refresh,
                        "total_ms": round(row["total"] / 1e6, 1),
                    },
                    who,
                    spanmap.entries("client-commit", "commit-schedule"),
                    episode,
                )
            )

    if not found and total >= THRESHOLDS["storm_total_per_s"] and stats["seconds"] >= 1:
        found.append(
            make(
                "commit-storm",
                2,
                sum(r["total"] for r in stats["commits"].values()) / 1e6,
                f"{where(episode)}: {total:.0f} commits/s across {len(stats['commits'])} surfaces",
                {"commits_per_s": round(total, 1), "surfaces": len(stats["commits"])},
                None,
                spanmap.entries("client-commit"),
                episode,
            )
        )

    return found


def frame_callback_rate(context, window, episode):
    refresh = context.refresh_hz()
    spans = [
        s
        for _, s in context.window_spans(window["begin"], window["end"])
        if s["name"] == "frame-callbacks"
    ]
    seconds = window["stats"]["seconds"]

    if (
        not refresh
        or seconds < 1
        or len(spans) / seconds < THRESHOLDS["callback_over_refresh"] * refresh
    ):
        return []

    rate = len(spans) / seconds

    return [
        make(
            "frame-callback-rate",
            2,
            sum(round(s["dur"] * 1000) for s in spans) / 1e6,
            f"{where(episode)}: frame callbacks {rate:.0f}/s on a {refresh:.0f} Hz display",
            {"callbacks_per_s": round(rate, 1), "refresh_hz": refresh},
            None,
            spanmap.entries("frame-callbacks"),
            episode,
        )
    ]


def compose_cost(context, window, episode):
    stats = window["stats"]
    stage = stats["stages"].get("compose")

    if (
        not stage
        or 100 * stage["cpu"] / 1e9 / stats["seconds"] < THRESHOLDS["compose_min_core_percent"]
    ):
        return []

    parts = {
        n: v
        for n, v in stats["names"].items()
        if spanmap.stage(n) == "compose" and spanmap.kind(n) == "cpu"
    }
    top = max(parts, key=parts.get)
    core = 100 * stage["cpu"] / 1e9 / stats["seconds"]

    return [
        make(
            "compose-cost",
            2,
            stage["cpu"] / 1e6,
            f"{where(episode)}: compose uses {core:.0f}% of a core, mostly {top} "
            f"({parts[top] / 1e6:.0f} ms); fence wait {stage['wait'] / 1e6:.0f} ms is not CPU",
            {
                "core_percent": round(core, 1),
                "cpu_ms_by_span": {k: round(v / 1e6, 1) for k, v in parts.items()},
            },
            None,
            spanmap.entries(top),
            episode,
        )
    ]


WINDOW_RULES = (
    main_thread_copy,
    full_damage,
    overdraw,
    commit_storm,
    frame_callback_rate,
    compose_cost,
)
