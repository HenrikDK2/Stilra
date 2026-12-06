"""Publish evidence collected from short-lived process exit tails."""

import json
from pathlib import Path
from uuid import uuid4

from .contract import CLOCK_DOMAIN, SCHEMA_VERSION

EXIT_LIMIT = 64
EXIT_BYTES = 512 * 1024


def identity():
    return {
        "schema_version": SCHEMA_VERSION,
        "clock_domain": CLOCK_DOMAIN,
        "capture_id": uuid4().hex,
        "boot_id": Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
    }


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
            tail.get(field) != capture[field] for field in ("schema_version", "boot_id", "clock_domain")
        ):
            continue

        pid, started = tail.get("pid"), tail.get("process_start_ticks")
        stamp = tail.get("exit_ns")
        source = tail.get("source")

        if (
            type(pid) is not int or type(started) is not int
            or type(stamp) is not int or not begin <= stamp < end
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
            row for row in tail["records"]
            if isinstance(row, dict)
            and row.get("pid") == pid and row.get("process_start_ticks") == started
            and type(row.get("timestamp_ns")) is int and begin <= row["timestamp_ns"] < end
        ]
        yield path.stem + ".evidence.json", tail
