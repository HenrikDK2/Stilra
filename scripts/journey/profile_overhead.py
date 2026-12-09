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

    # The collector owns samples.jsonl; the wm's ring (with tick_cpu_ns) is written beside it.
    rows = [
        json.loads(line)
        for name in ("samples.jsonl", "profiler.samples.jsonl")
        if (directory / name).exists()
        for line in (directory / name).read_text().splitlines()
    ]
    # Only the profiler's own rows (`source`) carry the sampler tick cost.
    ticks = [process for row in rows for process in row["processes"] if "source" in process]
    assert ticks, "no sampler rows with tick cost in samples.jsonl or profiler.samples.jsonl"
    assert all("tick_cpu_ns" in process for process in ticks), "rows lack tick_cpu_ns"

    # The dump's own block is in the capture it measured, not the next one.
    blocks = [event for event in trace if event["name"] == "dump-block"]
    assert blocks and blocks[0]["dur"] > 0, "dump-block span missing from its own capture"

    uploads = [event for event in trace if event["name"] in UPLOADS]
    routes = [event for event in trace if event["name"] == "surface-upload-path"]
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
        dump_block_span_ms=blocks[0]["dur"] / 1e3,
        upload_route_events=len(routes),
        upload_pinned_bytes=sum(event["args"]["arg2"] for event in routes),
        upload_staged_bytes=sum(event["args"]["arg1"] for event in routes),
        sampler_cpu_percent=sampler["cpu_percent"],
        sampler_heavy_us=sampler["heavy_cpu_ns"] / sampler["heavy_ticks"] / 1e3,
        sampler_row_heavy_us=sum(heavy) / len(heavy) / 1e3 if heavy else 0,
        sampler_row_light_us=sum(light) / len(light) / 1e3 if light else 0,
        wm_ring_reserved_kib=own["ring_bytes_reserved"] / 1024,
        upload_bytes=sum(event["args"]["arg1"] for event in uploads),
        upload_events=len(uploads),
    )
