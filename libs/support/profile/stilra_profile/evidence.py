"""Publish evidence collected from short-lived process exit tails."""

import json
from pathlib import Path
from uuid import uuid4

from .contract import CLOCK_DOMAIN, SCHEMA_VERSION, complete, read_sidecar

EXIT_LIMIT = 64
EXIT_BYTES = 512 * 1024


def identity():
    try:
        boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    except OSError:
        boot = None

    return {
        "schema_version": SCHEMA_VERSION,
        "clock_domain": CLOCK_DOMAIN,
        "capture_id": uuid4().hex,
        "boot_id": boot,
    }


def clock_mismatch(capture, profile):
    return any(
        capture.get(key) and profile.get(key) and capture[key] != profile[key]
        for key in ("schema_version", "clock_domain", "boot_id")
    )


def trace_coverage(capture, producer, dropped, overwritten):
    profile = producer.get("profile", {})
    exhausted = profile.get("lane_exhausted")
    loss = {
        "dropped": dropped - exhausted
        if type(dropped) is int and type(exhausted) is int and 0 <= exhausted <= dropped
        else None,
        "overwritten": overwritten,
        "lane_exhausted": exhausted,
    }
    start, end = profile.get("start_ns"), profile.get("end_ns")
    result = {"status": "complete", "start_ns": start, "end_ns": end, "loss": loss}
    begin = capture.get("start_mono_ns", 0)
    expected_end = begin + capture["duration_ns"]

    if clock_mismatch(capture, profile):
        return {**result, "status": "unavailable", "reason": "clock or schema mismatch"}

    if not all(
        capture.get(key) and capture[key] == profile.get(key)
        for key in ("boot_id", "clock_domain", "schema_version")
    ):
        return {**result, "status": "partial", "reason": "producer clock identity missing"}

    if not complete(result):
        return {**result, "status": "partial", "reason": "producer loss or unknown loss counters"}

    if type(start) is not int or type(end) is not int or start > begin or end < expected_end:
        return {
            **result,
            "status": "partial",
            "reason": "snapshot does not cover the capture window",
        }

    return result


def unavailable(reason, status="unavailable"):
    return {"status": status, "reason": reason, "loss": {}}


def coverage(capture, producers, dropped, overwritten, samples, directory):
    sources = {
        name: trace_coverage(capture, producer, dropped.get(name), overwritten.get(name))
        for name, producer in producers.items()
    }
    sources["frames"] = sources.get("wm.trace.json", unavailable("compositor trace missing"))
    sources["components"] = unavailable("component registration is best effort", "partial")

    if missing := capture.get("missing_component_dumps"):
        sources["components"]["missing"] = missing

    sources["process_samples"] = (
        unavailable("periodic samples can miss short-lived activity", "partial")
        if samples
        else unavailable("process sampling inactive")
    )
    sources["perf"] = (
        unavailable("sampled call stacks", "partial")
        if (directory / "perf.data").is_file()
        else unavailable("perf inactive, unavailable or denied")
    )
    sources["exit_spool"] = unavailable("exit tails are opt-in and may be evicted", "partial")

    return sources


def sidecars(directory, capture):
    accepted = []
    rejected = {}

    for path in sorted(directory.glob("*.evidence.json")):
        if path.name == "collector.evidence.json":
            continue

        try:
            data = read_sidecar(path, capture.get("capture_id"), capture.get("boot_id"))
            accepted.append(
                {"file": path.name, "source": data["source"], "coverage": data["coverage"]}
            )
        except (OSError, ValueError, TypeError, KeyError) as error:
            rejected[path.name] = str(error)

    return {"accepted": accepted, "rejected": rejected}


def exit_evidence(runtime, capture, live):
    directory = Path(runtime) / "stilra/profile/exit"
    begin = capture["start_mono_ns"]
    end = begin + capture["duration_ns"]
    candidates = []

    for path in directory.glob("*.trace"):
        try:
            candidates.append((path.stat().st_mtime_ns, path))
        except OSError:
            continue

    for _, path in sorted(candidates, reverse=True)[:EXIT_LIMIT]:
        try:
            with path.open("rb") as stream:
                payload = stream.read(EXIT_BYTES + 1)

            if len(payload) > EXIT_BYTES:
                continue

            tail = json.loads(payload)
        except (OSError, ValueError):
            continue

        if not isinstance(tail, dict) or any(
            tail.get(field) != capture[field]
            for field in ("schema_version", "boot_id", "clock_domain")
        ):
            continue

        pid, started = tail.get("pid"), tail.get("process_start_ticks")
        stamp = tail.get("exit_ns")
        source = tail.get("source")

        if (
            type(pid) is not int
            or type(started) is not int
            or type(stamp) is not int
            or not begin <= stamp < end
            or tail.get("capture_id") is not None
            or not isinstance(source, str)
            or path.name != f"{source}-{pid}-{started}.trace"
            or (pid, started) in live
            or not isinstance(tail.get("records"), list)
            or not isinstance(tail.get("coverage"), dict)
        ):
            continue

        live.add((pid, started))
        tail["capture_id"] = capture["capture_id"]
        tail["records"] = [
            row
            for row in tail["records"]
            if isinstance(row, dict)
            and row.get("pid") == pid
            and row.get("process_start_ticks") == started
            and type(row.get("timestamp_ns")) is int
            and begin <= row["timestamp_ns"] < end
        ]
        yield path.stem + ".evidence.json", tail
