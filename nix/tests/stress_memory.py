"""Validate RAM evidence from the real HEAD workload in the stress VM."""

import json

CLOCK = "linux-clock-monotonic"
PROCESS_FIELDS = (
    "rss_kib",
    "pss_kib",
    "private_kib",
    "shared_kib",
    "swap_kib",
    "swap_pss_kib",
    "minor_faults",
    "major_faults",
)
HOST_FIELDS = (
    "mem_available_kib",
    "swap_total_kib",
    "swap_free_kib",
    "swap_in_pages",
    "swap_out_pages",
    "memory_some_us",
    "memory_full_us",
    "io_some_us",
    "io_full_us",
)


def integer(value):
    assert type(value) is int and value >= 0, value
    return value


def interval(row, start_key, end_key):
    start, end = integer(row[start_key]), integer(row[end_key])
    assert start <= end, row
    return start, end


def identity(row, pid, started):
    assert integer(row["pid"]) == pid, row
    assert integer(row["process_start_ticks"]) == started, row


def checkpoint(row, pid, started):
    identity(row, pid, started)
    assert row["identity_error"] is None, row
    for fields, values in [(PROCESS_FIELDS, row), (HOST_FIELDS, row["host"])]:
        for field in fields:
            if values[field] is not None:
                integer(values[field])
    assert integer(row["pss_kib"]) > 0, row
    return interval(row, "read_start_ns", "read_end_ns")


def owner(directory, point, pid, started):
    number = integer(point["owner_checkpoint"])
    assert number > 0 and point["owner_error"] is None, point
    requested = interval(point, "owner_request_start_ns", "owner_request_end_ns")
    assert point["read_end_ns"] <= requested[0], point
    path = directory / f"memory-stats-{number}.json"
    raw = json.loads(path.read_text())
    assert integer(raw["schema_version"]) == 1 and integer(raw["id"]) == number, raw
    assert raw["clock_domain"] == CLOCK, raw
    identity(raw, pid, started)
    start, end = interval(raw, "sample_start_ns", "sample_end_ns")
    assert requested[0] <= start <= end <= requested[1], raw
    gauges, coverage = raw["gauges"], raw["coverage"]
    assert isinstance(gauges, list) and 0 < len(gauges) <= 4096, coverage
    assert coverage["status"] == "complete" and coverage["truncated"] is False, coverage
    assert integer(coverage["emitted_rows"]) == len(gauges), coverage
    assert all(integer(gauge["bytes"]) >= 0 for gauge in gauges), gauges
    assert any(gauge["bytes"] > 0 for gauge in gauges), gauges
    return path


def comparison(row, before, after, pid, started):
    identity(row, pid, started)
    assert row["status"] == "observed" and row["identity_status"] == "matched", row
    assert row["time_status"] == "ordered", row
    for key, raw in [("before_window", before), ("after_window", after)]:
        assert interval(row[key], "start_ns", "end_ns") == (
            raw["read_start_ns"],
            raw["read_end_ns"],
        ), row
    for group, fields, first, last in [
        ("process", PROCESS_FIELDS, before, after),
        ("host", HOST_FIELDS, before["host"], after["host"]),
    ]:
        for field in fields:
            value = row[group][field]
            begin, end = first[field], last[field]
            assert value["begin"] == begin and value["end"] == end, value
            if begin is None or end is None:
                assert value["status"] == "unavailable" and value["delta"] is None, value
            else:
                assert value["status"] == "observed" and value["delta"] == end - begin, value
                if field.endswith(("faults", "_pages", "_us")):
                    assert end >= begin, value


def memory_phases(directory, capture, diagnostics, expected_phases):
    path = directory / "stress.phases.json"
    raw = json.loads(path.read_text())
    pid, started = capture["wm_pid"], capture["process_start_ticks"]
    assert integer(raw["schema_version"]) == 1 and raw["clock_domain"] == CLOCK, raw
    assert integer(raw["wm_pid"]) == pid, raw
    phases, reported = raw["phases"], diagnostics["phases"]
    assert [phase["name"] for phase in phases] == list(expected_phases), phases
    assert reported["status"] == "complete" and len(reported["rows"]) == len(phases), reported
    paths, previous = [path], 0
    for phase, row in zip(phases, reported["rows"], strict=True):
        start, end = interval(phase, "start_ns", "end_ns")
        assert start < end and row["status"] == "observed", row
        assert all(row[key] == phase[key] for key in ["name", "start_ns", "end_ns"]), row
        before, after = phase["before"], phase["after"]
        first, last = checkpoint(before, pid, started), checkpoint(after, pid, started)
        for label, point in [("before", before), ("after", after)]:
            saved = owner(directory, point, pid, started)
            paths.append(saved)
            reported_owner = row["owners"][label]
            assert reported_owner["status"] == "complete", reported_owner
            assert reported_owner["file"] == saved.name, reported_owner
        stamps = [
            previous,
            *first,
            before["owner_request_start_ns"],
            before["owner_request_end_ns"],
            start,
            end,
            *last,
            after["owner_request_start_ns"],
            after["owner_request_end_ns"],
        ]
        assert stamps == sorted(stamps), (phase["name"], stamps)
        previous = stamps[-1]
        comparison(row["checkpoints"], before, after, pid, started)
        assert row["owners"]["status"] == "observed", row["owners"]
        peak = row["sampled_pss"]
        if integer(peak["sample_count"]) > 0:
            assert peak["status"] == "observed" and integer(peak["peak_kib"]) > 0, peak
            bounds = interval(peak, "peak_start_ns", "peak_end_ns")
            assert start <= bounds[0] <= bounds[1] <= end, peak
        else:
            assert peak["status"] == "unavailable" and peak["peak_kib"] is None, peak
    assert len(set(paths)) == len(paths), paths
    assert set(paths[1:]) == set(directory.glob("memory-stats-*.json")), paths
    return paths, previous


def memory_snapshot(directory, capture, reported):
    path = directory / "memory.snapshot.json"
    raw = json.loads(path.read_text())
    assert integer(raw["schema_version"]) == 1 and raw["clock_domain"] == CLOCK, raw
    identity(raw, capture["wm_pid"], capture["process_start_ticks"])
    assert reported["status"] == "observed" and reported["identity_status"] == "matched", reported
    previous = capture["dump_memory"]["before"]["read_end_ns"]
    for name in ("gauges", "pre_copy", "kernel", "heap_rollup", "allocator", "heap_sites"):
        observed = raw["pre_copy"] if name == "pre_copy" else raw["observation_windows"][name]
        start, end = interval(observed, "sample_start_ns", "sample_end_ns")
        assert previous <= start, (name, previous, start)
        assert interval(reported["windows"][name], "start_ns", "end_ns") == (start, end)
        previous = end
    assert previous <= capture["dump_memory"]["after"]["read_start_ns"], raw
    assert "pss_kib" in raw["late_heap"] and "pss_kib" in raw["pre_copy"]["heap"], raw
    assert "pss_kib" in reported["measurements"]["heap"], reported
    allocator_fields = {
        "system_bytes",
        "in_use_bytes",
        "free_bytes",
        "mapped_bytes",
        "releasable_bytes",
    }
    assert allocator_fields <= reported["measurements"]["allocator"].keys(), reported
    for group, late in [("heap", raw["late_heap"]), ("allocator", raw["allocator"])]:
        first, last = raw["pre_copy"][group] or {}, late or {}
        for field, measured in reported["measurements"][group].items():
            begin, end = first.get(field), last.get(field)
            for value in (begin, end):
                if value is not None:
                    integer(value)
            assert measured["begin"] == begin and measured["end"] == end, measured
            missing = begin is None or end is None
            assert measured["status"] == ("unavailable" if missing else "observed"), measured
            assert measured["delta"] == (None if missing else end - begin), measured
    return path


def memory_evidence(directory, report, expected_phases=("spawn", "actions", "settle", "idle")):
    names = ("capture.json", "memory-diagnostics.json", "memory-diagnostics.md")
    paths = [directory / name for name in names]
    capture = json.loads(paths[0].read_text())
    assert integer(capture["schema_version"]) == 1 and capture["clock_domain"] == CLOCK, capture
    pid, started = integer(capture["wm_pid"]), integer(capture["process_start_ticks"])
    assert pid > 0, capture
    diagnostics = json.loads(paths[1].read_text())
    assert integer(diagnostics["schema_version"]) == 1 and diagnostics["clock_domain"] == CLOCK
    assert report["memory"]["phase_diagnostics"] == diagnostics, report["memory"]
    assert paths[2].read_text().strip(), paths[2]
    phase_paths, last_owner = memory_phases(directory, capture, diagnostics, expected_phases)
    dump = capture["dump_memory"]
    assert dump["status"] in {"complete", "partial"}, dump
    first = checkpoint(dump["before"], pid, started)
    last = checkpoint(dump["after"], pid, started)
    assert last_owner <= first[0] <= first[1] <= last[0] <= last[1], dump
    assert diagnostics["dump"]["status"] == dump["status"], diagnostics["dump"]
    comparison(diagnostics["dump"]["checkpoints"], dump["before"], dump["after"], pid, started)
    paths.append(memory_snapshot(directory, capture, diagnostics["snapshot"]))
    return paths + phase_paths
