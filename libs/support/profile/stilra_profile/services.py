"""Join work requests, worker spans, and confirmed first presentation."""

from collections import defaultdict
import json

from .contract import read_sidecar


def service_key(record):
    return record["pid"], record["process_start_ticks"]


def service_time(record):
    return record["timestamp_ns"]


def service_latency(origin, target):
    bounds = origin.get("uncertainty_ns"), target.get("uncertainty_ns")

    if any(type(bound) is not int or bound < 0 for bound in bounds):
        return None

    elapsed = service_time(target) - service_time(origin)
    uncertainty = sum(bounds)

    return elapsed if elapsed > uncertainty else None


def service_kind(kind, component):
    if kind == "decode" and component == "wallpaper":
        return "service:image-decode"

    return kind if kind.startswith("service:") else None


def component_records(trace, component):
    """Translate native component trace stamps and retain their process generation."""
    pid = trace.get("processId")
    started = trace.get("processStartTicks")

    if type(pid) is not int or type(started) is not int:
        return

    for event in trace["traceEvents"]:
        kind = service_kind(event["name"], component)

        if event["pid"] != pid or kind is None:
            continue

        yield {
            "kind": kind,
            "pid": pid,
            "process_start_ticks": started,
            "timestamp_ns": round(event["ts"] * 1000),
            "uncertainty_ns": 1000,
            "duration_ns": round(event.get("dur", 0) * 1000),
            "args": event["args"] | {"component": component, "trace_lane": event["tid"]},
        }


def exit_records(tail):
    """Normalize the same service kinds and recorder lanes for exited producers."""
    component = tail["source"]

    for row in tail["records"]:
        if kind := service_kind(row["kind"], component):
            args = row["args"] | {"component": component}

            if "lane" in args:
                args["trace_lane"] = args["lane"]

            yield row | {"kind": kind, "args": args}


def presented_records(frames):
    """Adapt first-visible surface evidence published by the frame producer."""
    for frame in frames:
        stamp = frame.get("presented_ns")

        if stamp is None:
            continue

        for surface in frame.get("surfaces", ()):
            if surface.get("owner_pid") and surface.get("first_visible") is True:
                yield {
                    "kind": "surface-presented",
                    "timestamp_ns": stamp,
                    "uncertainty_ns": 0,
                    "frame_id": surface["frame_id"],
                    "output_id": surface["output_id"],
                    "args": surface,
                }


def analyze_services(records):
    """Join observed service stages in one validated monotonic capture."""
    stages = []
    requests = defaultdict(list)
    wire = defaultdict(list)
    startup = defaultdict(list)
    overlay = defaultdict(list)
    visible = defaultdict(list)
    wallpaper = defaultdict(list)

    for row in records:
        kind = row["kind"]

        args = row.get("args", {})

        if kind == "surface-presented" and args.get("first_visible") is True:
            owner = args.get("owner_pid"), args.get("owner_process_start_ticks")

            if None not in owner and row.get("timestamp_ns") is not None:
                visible[owner].append(row)

        if not kind.startswith("service:") or any(
            row.get(field) is None for field in ("pid", "process_start_ticks", "timestamp_ns")
        ):
            continue

        if row.get("duration_ns", 0) > 0 and args.get("arg3", 0) > 0:
            row = row | {"tid": args["arg3"]}

        stages.append(row)

        if kind == "service:wayland-connect":
            startup[service_key(row)].append(row)
        elif kind == "service:overlay-show":
            overlay[service_key(row)].append(row)
        elif kind in ("service:capture-ready", "service:portal-frame-ready"):
            wire[args["arg1"], args["arg2"], args["arg3"]].append(row)
        elif kind in ("service:wallpaper-prepare", "service:image-read", "service:image-decode"):
            if "trace_lane" in args:
                wallpaper[service_key(row), args["trace_lane"]].append(row)
        elif kind == "service:minute-clock-fire" and args.get("arg0", 0) > 0:
            requests["clock", service_key(row), args["arg0"]].extend(
                (row | {"timestamp_ns": args["arg0"], "kind": "minute-clock-deadline"}, row)
            )
        elif kind.startswith("service:files-"):
            requests["files", service_key(row), args["arg0"]].append(row)
        elif kind.startswith("service:screenshot-"):
            requests["screenshot", service_key(row), args["arg0"]].append(row)
        elif kind.startswith("service:pipewire-") or kind in (
            "service:portal-start",
            "service:portal-picker-result",
        ):
            requests["pipewire", service_key(row), args["arg0"]].append(row)

    joins = []

    def connect(origin, target):
        latency = service_latency(origin, target)

        if latency is not None:
            joins.append({"origin": origin, "target": target, "latency_ns": latency})

    for key, starts in startup.items():
        if len(starts) == 1 and visible[key]:
            connect(starts[0], min(visible[key], key=service_time))

    for key, shows in overlay.items():
        if visible[key]:
            first = min(visible[key], key=service_time)
            preceding = [row for row in shows if service_latency(row, first) is not None]

            if preceding:
                connect(max(preceding, key=service_time), first)

    for rows in wallpaper.values():
        parent = None

        for row in sorted(rows, key=service_time):
            if row["kind"] == "service:wallpaper-prepare":
                parent = row
            elif parent and service_time(row) < service_time(parent) + parent["duration_ns"]:
                connect(parent, row)

    for rows in wire.values():
        if len(rows) == 2:
            origin, target = sorted(rows, key=service_time)

            if (
                origin["kind"] == "service:capture-ready"
                and target["kind"] == "service:portal-frame-ready"
            ):
                connect(origin, target)

    origins = {
        "files": "service:files-submit",
        "pipewire": "service:portal-start",
        "screenshot": "service:screenshot-queued",
        "clock": "minute-clock-deadline",
    }

    for (family, _, _), rows in requests.items():
        starts = [row for row in rows if row["kind"] == origins[family]]

        if len(starts) == 1:
            for row in rows:
                if row is not starts[0]:
                    connect(starts[0], row)

    return {"stages": stages, "joins": joins}


def write_service_evidence(directory, _events, capture, _session, coverage, frames):
    """Publish observed service stages and joins for a collector report."""
    envelope = {
        key: capture.get(key) for key in ("capture_id", "boot_id", "clock_domain", "schema_version")
    }

    if not all(envelope.values()):
        return

    stages = []

    for path in sorted(directory.glob("*.trace.json")):
        if coverage.get(path.name, {}).get("status") == "unavailable":
            continue

        name = path.name.removesuffix(".trace.json")
        base, _, suffix = name.rpartition("-")
        stages.extend(
            component_records(json.loads(path.read_text()), base if suffix.isdigit() else name)
        )

    for path in sorted(directory.glob("*.evidence.json")):
        if not path.name.removesuffix(".evidence.json").rsplit("-", 1)[-1].isdigit():
            continue

        try:
            tail = read_sidecar(path, envelope["capture_id"], envelope["boot_id"])
        except (OSError, ValueError, TypeError, KeyError):
            continue

        if tail.get("exit_ns") is not None:
            stages.extend(exit_records(tail))

    result = analyze_services((*stages, *presented_records(frames)))
    records = result["stages"]

    for join in result["joins"]:
        origin, target = join["origin"], join["target"]
        records.append(
            {
                "kind": "service-latency",
                "timestamp_ns": origin["timestamp_ns"],
                "duration_ns": join["latency_ns"],
                "uncertainty_ns": origin["uncertainty_ns"] + target["uncertainty_ns"],
                "pid": origin["pid"],
                "process_start_ticks": origin["process_start_ticks"],
                "frame_id": target.get("frame_id"),
                "output_id": target.get("output_id"),
                "args": {"origin": origin, "target": target},
            }
        )

    envelope.update(
        source="services",
        coverage={
            "services": {"status": "partial", "reason": "observed stages only", "loss": {}},
        },
        records=records,
    )
    (directory / "services.evidence.json").write_text(json.dumps(envelope) + "\n")
