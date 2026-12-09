"""Markdown line builders shared by `report.md` sections."""

from .analysis import frame_time


def display(value, divisor=1, suffix=""):
    return "—" if value is None else f"{value / divisor:.2f}{suffix}"


def percentiles(row):
    if row is None:
        return "—"

    return "/".join(display(row[key], 1e6) for key in ("p50", "p95", "p99", "max"))


def output_lines(outputs):
    lines = ["", "## Frames (p50/p95/p99/max in ms)"]

    for output, row in list(outputs.items())[:16]:
        misses = ", ".join(f"{cause} {count}" for cause, count in row["miss_causes"].items())
        lines.extend(
            [
                f"- {output} · {row['frames']} frames · {row['missed']} misses"
                + (f" ({misses})" if misses else ""),
                f"  · frame {percentiles(row['frame_ns'])}"
                f" · input→photon {percentiles(row['input_to_photon_ns'])}"
                f" · commit→photon {percentiles(row['commit_to_photon_ns'])}",
                "  · "
                + " · ".join(
                    f"{stage} {percentiles(stats)}"
                    for stage, stats in row["stages_ns"].items()
                    if stats is not None
                ),
            ]
        )

    return lines


def frame_line(frame):
    stages = ", ".join(
        f"{key} {display(value, 1e6)}"
        for key, value in frame["stages_ns"].items()
        if value is not None
    )
    apps = ", ".join(
        f"{surface.get('app_id') or '?'} #{surface.get('surface_id', '?')}"
        for surface in frame.get("surfaces", [])[:20]
    )

    return (
        f"- {frame['output']} #{frame['frame']} · {frame_time(frame) / 1e6:.2f} ms"
        f" · {frame.get('miss_reason') or 'no classified miss'} · stages ms [{stages}]"
        f" · surfaces {apps or '—'}"
    )


def process_line(row):
    peak = row["peak"]
    split = (
        f" (user {row['user_percent']:.2f}% · kernel {row['system_percent']:.2f}%)"
        if row.get("user_percent") is not None and row.get("system_percent") is not None
        else ""
    )
    faults = (
        f" · minor faults {row['minor_faults']} ({row['minor_faults'] / seconds:.0f}/s)"
        if row.get("minor_faults") is not None and (seconds := row.get("seconds_observed"))
        else ""
    )

    return (
        f"- {row['name']} ({row['pid']}) · CPU {display(row['cpu_percent'], suffix='%')}{split}"
        f" · wake proxy {display(row['wakeups_per_s'], suffix='/s')}{faults}"
        f" · run queue {display(row['runqueue_ns'], 1e6, ' ms')}"
        f" · peak PSS/USS/RSS {display(peak.get('pss_kib'), 1024)}/"
        f"{display(peak.get('uss_kib'), 1024)}/{display(peak.get('rss_kib'), 1024)} MiB"
        f" · GPU {display(row['gpu_ns'], 1e6, ' ms')} / "
        f"{display(peak.get('gpu_memory_bytes'), 1024**2, ' MiB')}"
    )


def session_lines(session):
    lines = ["", "## Session"]

    keys = ("renderer", "gpu", "shm_import", "config", "version", "git_rev")

    for key in (*keys, "wayland_display", "os_release"):
        lines.append(f"- {key} · {session.get(key) or '—'}")

    if "overwritten_events" in session:
        lines.append(f"- Ring · {session['overwritten_events']} overwritten events")

    for output in session.get("outputs", [])[:16]:
        refresh = display(output.get("refresh_mhz"), 1000, " Hz")
        lines.append(
            f"- {output.get('name')} · {output.get('width')}×{output.get('height')}"
            f" · {refresh} · scale {output.get('scale')}"
        )

    builds = sorted(
        {
            f"{build['component']} {build['version']} ({build['git_rev']})"
            for build in session.get("builds", [])
            if build["component"] != "wm"
        }
    )

    if builds:
        lines.append("- Components · " + " · ".join(builds))

    return lines
