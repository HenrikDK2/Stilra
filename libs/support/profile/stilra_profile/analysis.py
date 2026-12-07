"""Frame distributions and ranked findings from the compositor export."""

from collections import Counter, defaultdict
import math


MISS_STAGES = {
    "compose_over_budget": "compose",
    "repaint_timer_late": "timer_late",
    "fence": "fence",
    "scanout": "flip",
}


def distribution(values):
    ordered = sorted(value for value in values if value is not None)

    if not ordered:
        return None

    return {
        "samples": len(ordered),
        **{f"p{rank}": ordered[math.ceil(rank * len(ordered) / 100) - 1] for rank in (50, 95, 99)},
        "max": ordered[-1],
    }


def frame_time(frame):
    return frame.get("duration_ns") or frame["stages_ns"].get("compose") or 0


def missed_time(frame):
    stage = MISS_STAGES.get(frame.get("miss_reason"))
    return frame["stages_ns"].get(stage) or frame_time(frame)


def summarize_frames(frames, applied, duration):
    outputs = defaultdict(list)

    for frame in frames:
        outputs[frame["output"]].append(frame)

    findings = []
    summary = {}

    for output, rows in outputs.items():
        misses = Counter(row["miss_reason"] for row in rows if row.get("miss_reason"))
        stages = {
            stage: distribution(row["stages_ns"].get(stage) for row in rows)
            for stage in sorted({key for row in rows for key in row["stages_ns"]})
        }
        summary[output] = {
            "frames": len(rows),
            "missed": sum(misses.values()),
            "miss_causes": dict(misses),
            "frame_ns": distribution(frame_time(row) or None for row in rows),
            "input_to_photon_ns": distribution(row.get("input_to_photon_ns") for row in rows),
            "commit_to_photon_ns": distribution(row.get("commit_to_photon_ns") for row in rows),
            "stages_ns": stages,
        }

        for reason, count in misses.items():
            worst = max((row for row in rows if row["miss_reason"] == reason), key=missed_time)
            refresh = worst.get("refresh_ns")
            measured = missed_time(worst)
            severity = measured / refresh if refresh else 1
            stage = MISS_STAGES.get(reason, "frame")
            findings.append(
                {
                    "kind": "deadline",
                    "score": max(severity, 1),
                    "count": count,
                    "output": output,
                    "cause": reason,
                    "evidence": f"{output}: {count}/{len(rows)} frames missed with {reason}; "
                    f"worst was frame {worst['frame']} at {measured / 1e6:.2f} ms {stage}",
                }
            )

        compose = stages.get("compose")

        if compose and compose["p99"]:
            for stage in ("blur", "shadow", "scale", "icc", "upload"):
                threshold = compose["p99"]
                shares = [
                    100 * row["stages_ns"][stage] / row["stages_ns"]["compose"]
                    for row in rows
                    if (row["stages_ns"].get("compose") or 0) >= threshold
                    and row["stages_ns"].get(stage) is not None
                ]

                if shares and (share := distribution(shares)["p50"]) >= 20:
                    findings.append(
                        {
                            "kind": "stage",
                            "score": share / 101,
                            "output": output,
                            "cause": stage,
                            "evidence": f"{stage} is {share:.0f}% of compose time on {output} "
                            f"(median share across {len(shares)} frames at or above compose p99)",
                        }
                    )

    return {
        "outputs": summary,
        "worst_frames": sorted(
            frames, key=lambda row: max(frame_time(row), missed_time(row)), reverse=True
        )[:20],
        "findings": sorted(
            findings, key=lambda finding: (-finding["score"], -finding.get("count", 0))
        ),
        **summarize_surfaces(frames, applied, duration),
    }


def summarize_surfaces(frames, applied, duration):
    surfaces = defaultdict(dict)
    app_ids = {}

    for frame in frames:
        for surface in frame.get("surfaces", ()):
            commit = surface.get("commit_sequence")
            key = surface["surface_id"]

            if surface.get("app_id") is not None:
                app_ids[key] = surface["app_id"]

            if commit is not None:
                latency = surface.get("commit_to_photon_ns")
                prior = surfaces[key].get(commit)

                if prior is None or (latency is not None and latency < prior):
                    surfaces[key][commit] = latency

    app_latencies = defaultdict(list)
    app_commits = Counter()
    rows = []

    for surface in sorted(surfaces.keys() | applied.keys()):
        app = app_ids.get(surface)
        latencies = surfaces[surface].values()
        commits = len(applied.get(surface, ()))
        rows.append(
            {"app_id": app, "surface_id": surface, **commit_metrics(commits, latencies, duration)}
        )

        if app is not None:
            app_commits[app] += commits
            app_latencies[app].extend(latencies)

    return {
        "surfaces": rows,
        "apps": [
            {"app_id": app, **commit_metrics(commits, app_latencies[app], duration)}
            for app, commits in app_commits.items()
        ],
    }


def commit_metrics(commits, latencies, duration):
    return {
        "commits": commits,
        "commits_per_s": commits / duration if duration else None,
        "commit_to_photon_ns": distribution(latencies),
    }


def generations(events, frames):
    """Count observed lifetime stages with distinct wire and applied identities."""
    counts = defaultdict(lambda: defaultdict(set))
    identities = defaultdict(dict)
    kinds = {
        "client-commit": "wire",
        "surface-queued": "queued",
        "surface-superseded": "superseded",
        "surface-applied": "applied",
    }

    for kind, stage in kinds.items():
        samples = events.get(kind)

        if samples is None:
            samples = [event for event in events.get("repaint", ()) if event["name"] == kind]

        for event in samples:
            args = event["args"]
            identity = round(event["ts"] * 1000) if stage == "wire" else args["arg1"]
            counts[args["arg0"]][stage].add(identity)

            if stage == "wire" and args["arg1"]:
                identities[args["arg0"]]["wayland_peer_pid"] = args["arg1"]

    for event in events.get("surface-xwayland", ()):
        args = event["args"]
        identities[args["arg0"]]["xwayland"] = {
            "xid": args["arg1"],
            "producer_pid": args["arg2"] or None,
            "resource_owner": args["arg3"],
        }

    for frame in frames:
        for surface in frame["surfaces"]:
            key = surface["surface_id"]

            for field in ("app_id", "xwayland"):
                if surface.get(field) is not None:
                    identities[key][field] = surface[field]

            if frame.get("presented_ns") is not None or frame.get("composited_ns") is not None:
                counts[key]["displayed"].add(surface["commit_sequence"])

    apps = defaultdict(Counter)
    surfaces = []

    for surface, stages in sorted(counts.items()):
        identity = identities[surface]
        totals = {stage: len(stages[stage]) for stage in (*kinds.values(), "displayed")}
        app = identity.get("app_id") or f"surface:{surface}"
        apps[app].update(totals)
        surfaces.append(dict(identity, surface_generation=surface, stages=totals))

    return {
        "basis": "observed trace and frame membership",
        "surfaces": surfaces,
        "apps": [{"app": app, "stages": dict(totals)} for app, totals in sorted(apps.items())],
    }
