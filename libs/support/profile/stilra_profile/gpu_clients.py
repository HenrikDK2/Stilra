"""Measure Vulkan passes and rank observed compositor work on client surfaces."""

from bisect import bisect_right
from collections import Counter, defaultdict

from . import surface_report
from .analysis import distribution, frame_time
from .gpu_jobs import KINDS, slow_stages, write_evidence as write_evidence
from .gpu_state import INTERVAL_NS

PATHS = {
    "surface-readback",
    "surface-full-upload",
    "surface-damage-upload",
    "surface-import",
    "surface-cpu-conversion",
    "surface-resample",
    "surface-zero-copy",
    "surface-cached-import",
    "surface-reimport",
    "surface-import-failed",
    "surface-direct",
}
GPU_SURFACE = {"gpu-scene-surface", "gpu-dmabuf-color", "gpu-upload-surface"}
SETUP = {
    "surface-buffer",
    "surface-buffer-geometry",
    "surface-applied",
    "surface-scene",
    "surface-client",
    "surface-lazy-gate",
    "surface-buffer-viewport",
    "surface-viewport-fallback",
    "surface-upload-path",
    "surface-oversized",
}
UPLOADS = {"surface-full-upload", "surface-damage-upload"}
WARN = ("readback", "full-upload", "cpu-conversion")


def analyze(directory, events, capture, session, coverage, _frames):
    rows = (event for kind in sorted(KINDS) for event in events.get(kind, ()))
    loss = coverage.get("wm.trace.json", {}).get("loss", {})
    write_evidence(directory, rows, capture, session, loss)


def gpu_pass(event):
    return (
        event["name"].startswith("gpu-")
        and event["name"] not in KINDS
        and event["ph"] == "X"
        and "arg1" in event["args"]
    )


def observed(event):
    return event["name"] in PATHS | SETUP | KINDS or gpu_pass(event)


def pass_summary(events):
    frames = defaultdict(Counter)

    for event in events:
        if gpu_pass(event):
            args = event["args"]
            stage = event["name"]

            if stage == "gpu-scene-surface":
                stage = "gpu-scene"
            elif stage == "gpu-upload-surface":
                stage = "gpu-upload"

            frames[event["pid"], args["arg0"]][stage] += args["arg1"]

    complete = [stages for stages in frames.values() if "gpu-output" in stages]
    total = sum(sum(stages.values()) for stages in complete)
    names = sorted({stage for stages in complete for stage in stages})

    return {
        stage: {
            **distribution(stages[stage] for stages in complete if stage in stages),
            "share_percent": (
                100 * sum(stages[stage] for stages in complete) / total if total else 0
            ),
        }
        for stage in names
    }


def buffer_info(args):
    packed = args["arg1"]
    width, height = divmod(args["arg3"], 2**32)

    return {
        "type": {1: "shm", 2: "dmabuf", 3: "single-pixel"}.get(packed & 0xFF),
        "format": (packed >> 32).to_bytes(4, "little").decode("ascii", "replace"),
        "modifier": args["arg2"],
        "width": width,
        "height": height,
    }


def buffer_geometry(row, args):
    buffer = row.get("buffer")

    if buffer:
        area = buffer["width"] * buffer["height"]
        scale, output_scale = divmod(args["arg1"], 2**32)
        row["buffer"].update(
            buffer_scale=scale,
            output_scale=output_scale / 120,
            damage_percent=100 * args["arg2"] / area if area else 0,
            viewport_source=bool(args["arg3"] & 1),
            viewport_destination=bool(args["arg3"] & 2),
            color_managed=bool(args["arg3"] & 4),
        )


def span_union(intervals):
    total = end = 0

    for start, stop in sorted(intervals):
        total += max(0, stop - max(start, end))
        end = max(end, stop)

    return total


def steady(row, path):
    return (
        row["counts"][path] >= 3
        and len(row["seconds"][path]) >= 2
        and row["seconds"][path][-1] - row["seconds"][path][0] >= 0.1
    )


def client_summary(events, surfaces, duration):
    apps = {row["surface_id"]: row["app_id"] for row in surfaces}
    rows = defaultdict(
        lambda: {
            "counts": Counter(),
            "seconds": defaultdict(list),
            "cpu": [],
            "gpu_ns": 0,
            **surface_report.blank(),
        }
    )

    end_us = max((event["ts"] for event in events), default=0)

    for event in sorted(events, key=lambda event: event["ts"]):
        name = event["name"]
        args = event["args"]

        if name in GPU_SURFACE and gpu_pass(event):
            rows[args["arg3"]]["gpu_ns"] += args["arg1"]

            if name == "gpu-upload-surface":
                rows[args["arg3"]]["upload"]["gpu_copy_ns"] += args["arg1"]

            continue

        if name not in PATHS | SETUP:
            continue

        row = rows[args["arg0"]]

        if name == "surface-client":
            row["client_id"] = f"{args['arg1']:016x}"
        elif name == "surface-buffer":
            row["buffer"] = buffer_info(args)

            if kind := row["buffer"]["type"]:
                row["counts"][f"buffer-{kind}"] += 1
        elif name == "surface-buffer-geometry":
            buffer_geometry(row, args)
        elif name in surface_report.EVENTS:
            surface_report.observe(row, name, args, event["ts"])
        elif name != "surface-scene":
            path = "commit" if name == "surface-applied" else name.removeprefix("surface-")
            row["counts"][path] += 1

            if path in WARN:
                row["seconds"][path].append(event["ts"] / 1e6)

            if name in UPLOADS:
                surface_report.upload(row["upload"], args)

        if event["ph"] == "X":
            start = round(event["ts"] * 1000)
            row["cpu"].append((start, start + round(event["dur"] * 1000)))

    result = []

    for surface, row in rows.items():
        result.append(
            {
                "surface_id": surface,
                "client_id": row.get("client_id"),
                "app_id": apps.get(surface),
                "wm_cpu_ns": span_union(row["cpu"]),
                "gpu_ns": row["gpu_ns"],
                "counts": dict(row["counts"]),
                "per_second": (
                    {path: count / duration for path, count in row["counts"].items()}
                    if duration
                    else {}
                ),
                "buffer": row.get("buffer"),
                **surface_report.evidence(row, end_us),
                "warnings": [path for path in WARN if steady(row, path)],
            }
        )

    return sorted(result, key=lambda row: -(row["wm_cpu_ns"] + row["gpu_ns"]))


def client_totals(surfaces, duration):
    clients = defaultdict(Counter)

    for surface in surfaces:
        if client := surface["client_id"]:
            clients[client].update(surface["counts"])

    return {
        client: {
            "counts": dict(counts),
            "per_second": {path: count / duration for path, count in counts.items()}
            if duration
            else {},
        }
        for client, counts in clients.items()
    }


def clock_summary(samples, frames):
    by_device = defaultdict(list)

    for sample in samples:
        by_device[sample["device"]].append(sample)

    slow_cutoff = distribution(frame_time(frame) for frame in frames)

    if slow_cutoff is None:
        return {}

    result = {}

    for device, rows in by_device.items():
        rows.sort(key=lambda row: row["mono_ns"])
        stamps = [row["mono_ns"] for row in rows]
        groups = defaultdict(list)

        for frame in frames:
            timestamp = frame.get("presented_ns") or frame["frame_ns"]
            index = bisect_right(stamps, timestamp) - 1

            if index >= 0 and timestamp - stamps[index] <= INTERVAL_NS * 2:
                slow = frame.get("missed_vblank") or frame_time(frame) >= slow_cutoff["p99"]
                group = "slow" if slow else "other"
                groups[group].append(rows[index])

        result[device] = {
            group: {
                "frames": len(matched),
                **{
                    key: distribution(row[key] for row in matched)
                    for key in ("core_mhz", "memory_mhz", "busy_percent")
                },
            }
            for group, matched in groups.items()
        }

    return result


def clock_findings(groups, samples):
    peaks = defaultdict(int)

    for row in samples:
        device = row["device"]
        peaks[device] = max(peaks[device], row["core_mhz"] or 0)

    for device, rows in groups.items():
        slow = rows.get("slow", {})
        core = slow.get("core_mhz")
        peak = peaks[device]

        if core and core["p50"] < peak / 2:
            yield {
                "kind": "gpu-clock",
                "cause": "low-gpu-clock",
                "evidence": f"GPU {device} core median was {core['p50']} MHz near "
                f"{core['samples']} slow frames (capture peak {peak} MHz). "
                "Clock samples show coincidence.",
            }


def summarize(events, surfaces, frames, samples, duration):
    costly = client_summary(events, surfaces, duration)
    return {
        "gpu_passes": pass_summary(events),
        "gpu_job_outliers": slow_stages(events),
        "costly_clients": costly,
        "client_paths": client_totals(costly, duration),
        "gpu_clocks": clock_summary(samples, frames),
    }


def markdown(data):
    lines = []

    if outliers := data.get("gpu_job_outliers"):
        lines += ["", "## GPU job outliers", ""]

        for stage, record in outliers.items():
            site = record["args"].get("submit_site") or "submit site unavailable"
            lines.append(f"- {stage} · {record['duration_ns'] / 1e6:.3f} ms · {site}")

    if passes := data["gpu_passes"]:
        lines += [
            "",
            "## Vulkan passes",
            "",
            "| Pass | p50 ms | p99 ms | GPU share |",
            "| --- | ---: | ---: | ---: |",
        ]

        for stage, stats in sorted(passes.items(), key=lambda item: -item[1]["share_percent"]):
            lines.append(
                f"| {stage} | {stats['p50'] / 1e6:.3f} | {stats['p99'] / 1e6:.3f} | "
                f"{stats['share_percent']:.1f}% |"
            )

    for device, groups in data["gpu_clocks"].items():
        lines += ["", f"## GPU clocks ({device})"]

        for group, row in groups.items():
            clocks = ", ".join(
                f"{key.removesuffix('_mhz')} {row[key]['p50']} MHz"
                for key in ("core_mhz", "memory_mhz")
                if row[key]
            )
            clocks = clocks or "clock unavailable"
            lines.append(f"- {group} frames ({row['frames']}) · median {clocks}")

    if clients := data["costly_clients"]:
        lines += [
            "",
            "## Costly clients",
            "",
            "Ranked by compositor span time plus attributed GPU time.",
            "",
            "| Surface | wm CPU ms | GPU ms | Commits/s | Steady-state warnings |",
            "| --- | ---: | ---: | ---: | --- |",
        ]
        ordered = [row for row in clients if row["warnings"]]
        ordered += [row for row in clients if not row["warnings"]][:24]
        top = {row["surface_id"] for row in ordered}

        for row in clients:
            if row["surface_id"] not in top:
                continue

            app = (row["app_id"] or "?").replace("|", "&#124;")
            warnings = ", ".join(row["warnings"]) or "—"
            lines.append(
                f"| {app} #{row['surface_id']} | {row['wm_cpu_ns'] / 1e6:.3f} | "
                f"{row['gpu_ns'] / 1e6:.3f} | {row['per_second'].get('commit', 0):.1f} | "
                f"{warnings} |"
            )

    return lines + surface_report.markdown(data)
