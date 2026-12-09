"""Verify Vulkan job attribution from real headless terminal repaints."""

import json
from pathlib import Path

import metrics
import profile_overhead
from visuals import deadline


def verify_memory_tree(directory, data):
    """The report names where wm memory sits, bounds the unowned part and names heap call sites."""
    budget = data["memory"]["idle_budget"]
    assert budget, "memory.snapshot.json carries no kernel classes"
    assert budget["wm_pss_kib"] > 0 and budget["groups"], budget
    assert "Heap (brk + glibc arenas)" in budget["groups"], list(budget["groups"])
    fraction = budget["unclassified_fraction"]
    assert fraction is not None and fraction < budget["unclassified_limit"], (
        fraction,
        budget["unclassified_kib"],
        budget["top_plain_anon"],
    )
    assert budget["allocator"]["live_kib"] > 0, budget["allocator"]
    pixels = budget["pixels"]
    metrics.record(
        pixels_pss_kib=pixels["kernel_pss_kib"],
        pixels_tracked_kib=pixels["tracked_kib"],
        pixels_gap_percent=100 * (pixels["gap_fraction"] or 0),
    )
    assert pixels and pixels["kernel_pss_kib"] > 0 and pixels["within_limit"], pixels

    heap = budget["heap"]
    assert heap["live_samples"] > 0 and heap["top"], heap
    named = [row for row in heap["top"] if row["function"] != "?"]
    assert named, f"no heap call site resolved to a function: {heap['top'][:3]}"
    assert all(row["live_bytes"] > 0 and row["subsystem"] for row in heap["top"]), heap["top"]
    assert "## Idle budget: memory" in (directory / "report.md").read_text()

    components = data["memory"]["component_heaps"]
    resolved = [
        row["component"]
        for row in components
        if any(site["location"] not in ("?", "") for site in row["top"])
    ]
    assert any(name.startswith("panel") for name in resolved), (
        "no panel heap call site resolved to file:line",
        [(row["component"], row["live_samples"], row["top"][:2]) for row in components],
    )
    assert "## Component heap by call site" in (directory / "report.md").read_text()


def verify(desktop):
    profile = desktop.run
    directory = Path(profile("stilra-profile", "start", "--no-perf").decode().strip())
    trigger = Path(desktop.env["XDG_RUNTIME_DIR"]) / "profile-gpu-probe"
    pending = trigger.with_suffix(".pending")
    probes = {
        "baseline": "32b576",
        "submit": "7912bb",
        "dependency": "df7620",
        "backdrop": "acca25",
        "pipeline": "23bcd7",
        "allocation": "b52f37",
    }

    try:
        for probe, color in probes.items():
            desktop.step(f"map a terminal during GPU profile probe {probe}")

            if probe != "baseline":
                pending.write_text(probe)
                pending.replace(trigger)

            app_id = f"profile-{probe}"
            expected = tuple(bytes.fromhex(color))

            command = ["foot", "--maximized", "-a", app_id]

            for mode in ("dark", "light"):
                command.extend(("-o", f"colors-{mode}.background={color}"))

            with deadline(f"terminal did not paint probe {probe}"):
                with desktop.launch(command, app_id.encode()):
                    desktop.until_frame(lambda frame: frame.pixel(960, 540) == expected)
    finally:
        profile("stilra-profile", "stop")
        trigger.unlink(missing_ok=True)
        pending.unlink(missing_ok=True)

    data = json.loads((directory / "report.json").read_text())
    trace = json.loads((directory / "wm.trace.json").read_text())["traceEvents"]
    profile_overhead.verify(directory, trace)
    verify_memory_tree(directory, data)
    jobs = data["gpu_job_outliers"]
    renderer = desktop.env["STILRA_HEADLESS_RENDERER"]
    assert data["session"]["outputs"][0]["scale"] == 1.15, data["session"]

    evidence = json.loads((directory / "gpu.evidence.json").read_text())
    index = data["evidence"]
    assert any(row["file"] == "gpu.evidence.json" for row in index["accepted"]), index
    assert evidence["coverage"]["driver_shader_cache"]["status"] == "unavailable", evidence

    if renderer == "software":
        assert not evidence["records"], evidence
        assert all(row["status"] == "unavailable" for row in evidence["coverage"].values())
        assert not jobs and not data["gpu_passes"], jobs
        assert not any(event["name"].startswith("gpu-job-") for event in trace)

        return

    capabilities = {
        "heap_budget": ("gpu-job-memory", None),
        "fence_signal": ("gpu-job-fence", "arg1"),
        "dependency_signal": ("gpu-job-dependency", "arg2"),
    }

    for capability, (kind, signal) in capabilities.items():
        available = any(
            event["name"] == kind and (signal is None or event["args"][signal]) for event in trace
        )
        status = evidence["coverage"][capability]["status"]
        assert status == ("partial" if available else "unavailable"), evidence

    capture = data["capture"]
    assert capture["process_start_ticks"] > 0, capture
    assert evidence["records"]
    assert all(
        row["pid"] == capture["wm_pid"]
        and row["process_start_ticks"] == capture["process_start_ticks"]
        for row in evidence["records"]
    )

    stages = (
        "gpu-job-submit-delay",
        "gpu-job-test-dependency",
        "gpu-test-backdrop",
        "gpu-pipeline-create",
    )

    for stage in stages:
        row = jobs[stage]
        assert row["submit_id"] is not None, row
        assert row["args"]["submit_site"].endswith("hdr::submit (SDR)"), row
        assert row["duration_ns"] > 0, row
        assert any(
            record["kind"] == row["kind"]
            and record["submit_id"] == row["submit_id"]
            and record["args"] == row["args"]
            for record in evidence["records"]
        ), row

    assert jobs["gpu-job-submit-delay"]["duration_ns"] >= 2_000_000, jobs
    dependency = jobs["gpu-job-test-dependency"]
    assert dependency["duration_ns"] >= 2_000_000, dependency
    wait = dependency["args"]
    assert wait["stage_mask"] == 1, dependency
    assert wait["signal_lower_bound_ns"] <= wait["signal_upper_bound_ns"], dependency
    submits = {
        event["args"]["arg0"]: event["args"]["arg2"]
        for event in trace
        if event["name"] == "gpu-job-submit"
    }
    (pressure,) = [event for event in trace if event["name"] == "gpu-job-allocation"]
    allocation_submit = pressure["args"]["arg0"]
    assert submits[allocation_submit] == 2 and pressure["args"]["arg1"] >= 16 << 20, pressure
    affected = {jobs[stage]["submit_id"] for stage in stages}
    affected.add(allocation_submit)
    assert len(affected) == 5 and submits.keys() - affected, (affected, submits)
