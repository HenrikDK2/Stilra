"""Check the profiler cost and per-surface evidence in a real capture; keep the numbers."""

import json

import metrics

UPLOADS = {"surface-full-upload", "surface-damage-upload"}


def verify(directory, trace):
    """`directory` is a finished capture; `trace` its `wm.trace.json` events."""
    profiler = json.loads((directory / "profiler.json").read_text())
    sampler = profiler["resource_sampler"]
    wakeups = json.loads((directory / "wm.wakeups.json").read_text())
    own = wakeups["profiler"]
    text = (directory / "report.md").read_text()

    assert profiler["loop_block_ns"] > 0, profiler
    assert sampler["heavy_ticks"] >= 1 and sampler["heavy_cpu_ns"] > 0, sampler
    assert sampler["heavy_ticks"] <= sampler["ticks"], sampler
    assert own["ring_bytes_reserved"] > 0 and own["sampler"]["ticks"] > 0, own
    assert "Per process:" in text and f"wm ({wakeups['pid']})" in text, text

    path = directory / "samples.jsonl"
    rows = [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []
    # Only the profiler's own rows (`source`) carry the sampler tick cost.
    ticks = [process for row in rows for process in row["processes"] if "source" in process]
    assert all("tick_cpu_ns" in process for process in ticks), "rows lack tick_cpu_ns"

    uploads = [event for event in trace if event["name"] in UPLOADS]
    gates = [event for event in trace if event["name"] == "surface-lazy-gate"]

    if uploads:
        assert any(event["args"]["arg1"] > 0 and event["args"]["arg2"] > 0 for event in uploads)
        assert "## Surface uploads" in text, text

    if gates:
        assert "## Why not lazy" in text, text

    heavy = [process["tick_cpu_ns"] for process in ticks if process["heavy"]]
    light = [process["tick_cpu_ns"] for process in ticks if not process["heavy"]]
    metrics.record(
        loop_block_ms=profiler["loop_block_ns"] / 1e6,
        sampler_cpu_percent=sampler["cpu_percent"],
        sampler_heavy_us=sampler["heavy_cpu_ns"] / sampler["heavy_ticks"] / 1e3,
        sampler_row_heavy_us=sum(heavy) / len(heavy) / 1e3 if heavy else 0,
        sampler_row_light_us=sum(light) / len(light) / 1e3 if light else 0,
        wm_ring_reserved_kib=own["ring_bytes_reserved"] / 1024,
        upload_bytes=sum(event["args"]["arg1"] for event in uploads),
        upload_events=len(uploads),
    )
