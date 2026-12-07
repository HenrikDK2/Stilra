"""Join Vulkan queue, pass, dependency and host fence evidence."""

import json

from .contract import CLOCK_DOMAIN, SCHEMA_VERSION

GPU_JOB_PASSES = (
    "unknown",
    "gpu-upload",
    "gpu-upload-surface",
    "gpu-effects",
    "gpu-backdrop",
    "gpu-blur-downsample",
    "gpu-blur-horizontal",
    "gpu-blur-vertical",
    "gpu-scene",
    "gpu-scene-surface",
    "gpu-sdr-scene",
    "gpu-hdr-scene",
    "gpu-hdr-light",
    "gpu-hdr-code",
    "gpu-display-overlay",
    "gpu-capture-readback",
    "gpu-output",
    "gpu-test-backdrop",
    "gpu-dmabuf-color",
)
SITES = {
    1: "render::gpu::compose::record_and_submit → Uploads::tuned_output",
    2: "render::gpu::compose::record_and_submit → hdr::submit (SDR)",
    3: "render::gpu::compose::record_and_submit → hdr::submit (HDR)",
}
KINDS = {
    "gpu-job-submit",
    "gpu-job-export",
    "gpu-job-pass",
    "gpu-job-pass-clock",
    "gpu-job-fence",
    "gpu-job-memory",
    "gpu-job-allocation",
    "gpu-job-submit-delay",
    "gpu-job-dependency",
    "gpu-job-test-dependency",
    "gpu-pipeline-create",
    "gpu-pipeline-cache",
}


def decode(event):
    kind = event["name"]
    values = event["args"]
    submit, first, second, third = (values[f"arg{index}"] for index in range(4))
    args = {}
    row = {
        "kind": kind,
        "pid": event["pid"],
        "timestamp_ns": round(event["ts"] * 1000),
        "uncertainty_ns": 0,
        "submit_id": submit or None,
        "args": args,
    }

    if "dur" in event:
        row["duration_ns"] = round(event["dur"] * 1000)

    if kind == "gpu-job-submit":
        row["frame_id"] = first
        args.update(submit_site_id=second, submit_site=SITES.get(second), dependency_count=third)
    elif kind in ("gpu-job-pass", "gpu-job-pass-clock"):
        stage, surface = divmod(first, 1 << 32)
        args.update(pass_name=GPU_JOB_PASSES[stage] if stage < len(GPU_JOB_PASSES) else None)
        args["surface_id"] = surface or None

        if kind == "gpu-job-pass":
            del row["timestamp_ns"], row["uncertainty_ns"]
            args.update(start_tick=second, end_tick=third)
        else:
            row.update(uncertainty_ns=second, duration_ns=third)
    elif kind == "gpu-job-fence":
        args.update(signal_ns=first or None, signal_to_wake_ns=None)

        if first:
            args["signal_to_wake_ns"] = row["timestamp_ns"] - first
    elif kind == "gpu-job-dependency":
        args.update(surface_id=first, signal_ns=second or None, stage_mask=third)

        if not second:
            row.pop("duration_ns", None)
    elif kind == "gpu-job-test-dependency":
        args.update(signal_lower_bound_ns=first, signal_upper_bound_ns=second, stage_mask=third)
    elif kind == "gpu-job-memory":
        args.update(heap_index=first, estimated_usage_bytes=second, estimated_budget_bytes=third)
    elif kind == "gpu-job-allocation":
        args["allocated_bytes"] = first
    elif kind == "gpu-pipeline-cache":
        args.update(hit=bool(first), format=second, modifier=third)

    return row


def jobs(events):
    records = [decode(event) for event in events if event["name"] in KINDS]
    submits = {
        (row["pid"], row["submit_id"]): row for row in records if row["kind"] == "gpu-job-submit"
    }
    first_pass = {}

    for row in records:
        key = (row["pid"], row["submit_id"])

        if row["kind"] == "gpu-job-pass-clock":
            if key not in first_pass or row["timestamp_ns"] < first_pass[key]["timestamp_ns"]:
                first_pass[key] = row

            if row["args"]["pass_name"] == "gpu-output":
                row["args"]["completion_ns"] = row["timestamp_ns"] + row["duration_ns"]

        if submit := submits.get(key):
            row["frame_id"] = submit["frame_id"]
            row["args"]["submit_site"] = submit["args"]["submit_site"]

            if row["kind"] == "gpu-job-dependency" and row["args"]["signal_ns"] is not None:
                # This fence was pending after enqueue began. The queue could
                # still have executed stages outside the semaphore's wait scope.
                row["args"]["pending_after_submit_ns"] = max(
                    0, row["args"]["signal_ns"] - submit["timestamp_ns"]
                )

    for key, submit in submits.items():
        if interval := first_pass.get(key):
            # GPU work can start during the host call. Treat overlap as an
            # observation rather than clipping it to a zero queue delay.
            submit["args"]["submit_to_gpu_start_ns"] = (
                interval["timestamp_ns"] - submit["timestamp_ns"]
            )
            submit["args"]["submit_to_gpu_start_uncertainty_ns"] = interval["uncertainty_ns"]
        else:
            submit["args"]["submit_to_gpu_start_ns"] = None
            submit["args"]["submit_to_gpu_start_uncertainty_ns"] = None

    return records


def coverage(records, kinds, loss, reason):
    seen = {row["kind"] for row in records}

    if not kinds & seen:
        return {"status": "unavailable", "reason": reason, "loss": loss}

    return {
        "status": "partial",
        "reason": "observed compositor graphics queue samples",
        "loss": loss,
    }


def write_evidence(directory, events, capture, session, loss, *, producers=None):
    """Write sidecar only when the collector can identify the process generation."""
    from .report import atomic

    if not all(capture.get(key) for key in ("capture_id", "boot_id")):
        return None

    records = []
    start_ticks = capture.get("process_start_ticks")
    compositor_pid = capture.get("wm_pid")

    if start_ticks is None and producers:
        identity = producers.get("wm.trace.json", {})

        if identity.get("pid") == compositor_pid:
            start_ticks = identity.get("process_start_ticks")

    if start_ticks and compositor_pid:
        for row in jobs(events):
            if row["pid"] == compositor_pid:
                row["process_start_ticks"] = start_ticks
                records.append(row)

    reason = (
        "software renderer"
        if session.get("renderer") == "software"
        else "capability or capture unavailable"
    )
    document = {
        "schema_version": SCHEMA_VERSION,
        "capture_id": capture["capture_id"],
        "boot_id": capture["boot_id"],
        "clock_domain": CLOCK_DOMAIN,
        "source": "gpu",
        "coverage": {
            "submit": coverage(records, {"gpu-job-submit"}, loss, reason),
            "gpu_clock": coverage(records, {"gpu-job-pass-clock"}, loss, reason),
            "device_ticks": coverage(records, {"gpu-job-pass", "gpu-job-pass-clock"}, loss, reason),
            "dependencies": coverage(records, {"gpu-job-dependency"}, loss, reason),
            "dependency_signal": coverage(
                [row for row in records if row["args"].get("signal_ns")],
                {"gpu-job-dependency"},
                loss,
                reason,
            ),
            "fence_signal": coverage(
                [row for row in records if row["args"].get("signal_ns")],
                {"gpu-job-fence"},
                loss,
                reason,
            ),
            "pipeline_create": coverage(records, {"gpu-pipeline-create"}, loss, reason),
            "pipeline_cache": coverage(records, {"gpu-pipeline-cache"}, loss, reason),
            "driver_shader_cache": {
                "status": "unavailable",
                "reason": "Vulkan driver cache feedback is unobserved",
                "loss": loss,
            },
            "heap_budget": coverage(records, {"gpu-job-memory"}, loss, reason),
        },
        "records": records,
    }
    content = json.dumps(document) + "\n"
    atomic(directory, "gpu.evidence.json", lambda path: path.write_text(content))

    return document


def slow_stages(events):
    rows = {}

    for record in jobs(events):
        duration = record.get("duration_ns")
        kind = record["kind"]

        if duration is None or kind not in (
            "gpu-job-submit",
            "gpu-job-submit-delay",
            "gpu-job-dependency",
            "gpu-job-test-dependency",
            "gpu-job-pass",
            "gpu-job-pass-clock",
            "gpu-pipeline-create",
        ):
            continue

        stage = record["args"].get("pass_name", kind)

        if stage not in rows or duration > rows[stage]["duration_ns"]:
            rows[stage] = record

    return dict(sorted(rows.items(), key=lambda item: -item[1]["duration_ns"]))
