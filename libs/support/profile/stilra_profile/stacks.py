"""Join deep stack evidence to monotonic windows and process lifetimes."""

from collections import Counter, defaultdict
import json
from pathlib import Path
from tempfile import NamedTemporaryFile, TemporaryDirectory

from .analysis import frame_time, missed_time
from .attribution import input_links
from .contract import CLOCK_DOMAIN, SCHEMA_VERSION, read_sidecar
from .perf import EVENTS, SYNTHETIC_OFFCPU_TIME, command, decode
from .stack_windows import (
    IDENTITY,
    THREAD,
    WINDOWS,
    end,
    exclusive_spans,
    graphs,
    key,
    ranked,
    stack_names,
)


WINDOW_FIELDS = (*THREAD, "output_id", "frame_id", "input_id", "submit_id")


def perf_records(directory):
    path = directory / "perf-status.json"
    sources = json.loads(path.read_text()) if path.exists() else {}
    coverage = {
        "kernel_stacks": {"status": "unavailable", "reason": "user-space capture"},
    }
    records = []

    for source in EVENTS:
        status = sources.get("sources", {}).get(
            source,
            {
                "status": "unavailable",
                "reason": "perf capture metadata absent",
            },
        )
        rows, status = decode(directory, source, status)
        coverage[source] = status
        excluded = 0

        for sample in rows:
            pid, tid = str(sample["pid"]), str(sample["tid"])
            before = sources["before"].get(pid, {})
            after = sources["after"].get(pid, {})
            started = before.get("start")
            thread_started = before.get("threads", {}).get(tid)
            end_ns = sample["timestamp_ns"]
            duration_ns = sample["period_ns"] if source == "off_cpu" else 0
            start_ns = end_ns - duration_ns

            if (
                started is None
                or started != after.get("start")
                or thread_started is None
                or thread_started != after.get("threads", {}).get(tid)
                or end_ns >= SYNTHETIC_OFFCPU_TIME
                or duration_ns < 0
                or start_ns < status["start_ns"]
                or end_ns >= status["end_ns"]
            ):
                excluded += 1
                continue

            frames = list(reversed(sample["leaf_first"]))
            record = {
                "kind": f"stack-{source}",
                "pid": sample["pid"],
                "process_start_ticks": started,
                "tid": sample["tid"],
                "thread_start_ticks": thread_started,
                "timestamp_ns": start_ns,
                "args": {
                    "component": before["name"],
                    "thread": sample["name"],
                    "frames": frames,
                    "period_ns": sample["period_ns"],
                },
            }

            if source == "off_cpu":
                record["duration_ns"] = duration_ns
            else:
                record["uncertainty_ns"] = 0

            records.append(record)

        selection = [
            record["args"]["frames"] for record in records if record["kind"] == f"stack-{source}"
        ]
        status.update(
            samples=len(rows),
            excluded_samples=excluded,
            samples_with_callers=sum(len(frames) > 1 for frames in selection),
            samples_with_resolved_leaf=sum(
                bool(frames) and frames[-1]["function"] != "[unknown]" for frames in selection
            ),
            samples_with_inline=sum(
                any(frame["inline"] for frame in frames) for frames in selection
            ),
        )

    return records, coverage


def retained(records):
    """Rank observed live allocations by owning process and allocation stack."""
    live = {}
    seen = set()
    invalid = set()
    events = (row for row in records if row["kind"] in ("heap-alloc", "heap-free"))

    for row in sorted(events, key=lambda row: row.get("timestamp_ns", -1)):
        identity = key(row, (*IDENTITY, "allocation_id"))
        size = row.get("args", {}).get("bytes")

        if (
            None in identity
            or row.get("uncertainty_ns") != 0
            or type(row.get("timestamp_ns")) is not int
        ):
            invalid.add(identity)
        elif row["kind"] == "heap-free":
            if (allocation := live.pop(identity, None)) is None or end(allocation) >= row[
                "timestamp_ns"
            ]:
                invalid.add(identity)
        elif identity in seen or type(size) is not int or size <= 0:
            invalid.add(identity)
        else:
            seen.add(identity)
            live[identity] = row

    groups = defaultdict(Counter)

    for identity, row in live.items():
        if identity not in invalid:
            groups[identity[:2]][stack_names(row)] += row["args"]["bytes"]

    return {
        "processes": [
            {**dict(zip(IDENTITY, owner)), "held_bytes": ranked(weights)}
            for owner, weights in groups.items()
        ],
        "invalid_lifetimes": len(invalid),
        "observed_lifetimes": len(seen - invalid),
    }


def heaptrack(path):
    """Return folded stack weights in retained bytes at heaptrack capture end."""
    with TemporaryDirectory(prefix="stilra-heap-") as directory:
        folded = Path(directory) / "retained.txt"
        result = command(
            ["heaptrack_print", "-f", path, "-F", folded, "--flamegraph-cost-type", "leaked"]
        )

        if result.returncode or not folded.exists():
            return {
                "status": "unavailable",
                "reason": result.stderr.strip() or "missing heaptrack output",
            }

        weights = Counter()

        with folded.open() as stream:
            for line in stream:
                stack, _, size = line.rstrip().rpartition(" ")

                if stack and size.isdecimal() and int(size):
                    weights[tuple(stack.removesuffix(";").split(";"))] += int(size)

    return {"status": "partial", "reason": "heaptrack end snapshot", "held_bytes": ranked(weights)}


def analyze(directory, capture_id, boot_id, records, rejected):
    """Write stack evidence and return report sections for the same capture."""
    samples, coverage = perf_records(directory)

    if rejected:
        coverage["sidecars"] = {
            "status": "partial",
            "reason": "incompatible evidence excluded",
            "rejected": rejected,
        }

    windows, causes = graphs(samples, records)
    submit_sites = [
        {
            **{field: row[field] for field in WINDOW_FIELDS if field in row},
            "function": row["args"]["submit_site"],
        }
        for row in records
        if row["kind"] == "gpu-job-submit"
        and row.get("submit_id") is not None
        and row.get("args", {}).get("submit_site")
    ]
    heap = retained(records)
    observed = heap["observed_lifetimes"] or heap["invalid_lifetimes"]
    coverage["heap"] = {
        "status": "partial" if observed else "unavailable",
        "reason": "observed allocation lifetimes",
    }
    summary = {
        "windows": windows,
        "causes": causes,
        "cpu_spans": exclusive_spans(samples, records),
        "submit_sites": submit_sites,
        "heap": heap,
        "heaptrack": {path.name: heaptrack(path) for path in directory.glob("heaptrack.*.zst")},
    }
    document = {
        "schema_version": SCHEMA_VERSION,
        "clock_domain": CLOCK_DOMAIN,
        "source": "stacks",
        "capture_id": capture_id,
        "boot_id": boot_id,
        "coverage": coverage,
        "records": samples,
        "summary": summary,
    }

    with NamedTemporaryFile(mode="w", dir=directory, delete_on_close=False) as artifact:
        json.dump(document, artifact)
        artifact.close()
        Path(artifact.name).replace(directory / "stacks.evidence.json")

    with NamedTemporaryFile(mode="w", dir=directory, delete_on_close=False) as artifact:
        artifact.write("\n".join(" ".join(line.splitlines()) for line in stack_lines(document)))
        artifact.write("\n")
        artifact.close()
        Path(artifact.name).replace(directory / "stacks.md")


def capture_stacks(directory, events, capture, _session, _coverage, frames):
    perf_status = directory / "perf-status.json"
    status = json.loads(perf_status.read_text()) if perf_status.exists() else {}
    capture_id = capture.get("capture_id", directory.name)
    boot_id = capture.get("boot_id", status.get("boot_id"))

    if not capture_id or not boot_id:
        return

    records = []
    rejected = {}

    for path in sorted(directory.glob("*.evidence.json")):
        if path.name == "stacks.evidence.json":
            continue

        try:
            records.extend(read_sidecar(path, capture_id, boot_id)["records"])
        except (OSError, ValueError, KeyError) as error:
            rejected[path.name] = str(error)

    wm_pid = int(capture.get("wm_pid", 0))
    owner = {
        "pid": wm_pid,
        "process_start_ticks": capture.get("process_start_ticks")
        or status.get("before", {}).get(str(wm_pid), {}).get("start"),
    }

    observed_windows = WINDOWS.intersection(row["kind"] for row in records)

    if "stack-frame-window" not in observed_windows:
        worst = sorted(frames, key=lambda row: max(frame_time(row), missed_time(row)), reverse=True)

        for frame in worst[:20]:
            start = frame.get("repaint_wake_ns") or frame.get("compose_start_ns")
            finish = frame.get("presented_ns") or frame.get("compose_end_ns")

            if start is not None and finish is not None and start < finish:
                records.append(
                    {
                        **owner,
                        "kind": "stack-frame-window",
                        "frame_id": frame["frame"],
                        "timestamp_ns": start,
                        "duration_ns": finish - start,
                        "args": {"output": frame["output"], "cause": frame.get("miss_reason")},
                    }
                )

    if "stack-input-window" not in observed_windows:
        for row in input_links(events, frames)[-20:]:
            start, finish = row["input_ns"] or row["dispatch_ns"], row["presented_ns"]

            if start is not None and finish is not None and start < finish:
                records.append(
                    {
                        **owner,
                        "kind": "stack-input-window",
                        "frame_id": row["frame"],
                        "timestamp_ns": start,
                        "duration_ns": finish - start,
                        "args": {"output": row["output"], "basis": "inferred keyboard candidate"},
                    }
                )

    analyze(directory, capture_id, boot_id, records, rejected)


ANALYZER = (("key-dispatch", "key-delivery-surface", "client-commit"), capture_stacks)


def stack_lines(document):
    """Render the leading chains from the machine-readable stack report."""
    yield ""
    yield "## Function attribution"

    for source, status in document["coverage"].items():
        yield f"- {source}: {status['status']} · {status.get('reason', '')}"

    summary = document["summary"]

    for row in summary.get("windows", []):
        window = row["window"]
        label = f"{window['kind']} frame {window.get('frame_id')} input {window.get('input_id')}"
        cause = window.get("args", {}).get("cause")

        for thread in row["threads"]:
            lead = thread["stacks"][0]
            chain = " → ".join(lead["frames"])
            yield (
                f"- {label} · {cause or 'unclassified'} · {thread['component']} tid "
                f"{thread['tid']} · {thread['kind']} · {chain} ({lead['weight']} {thread['unit']})"
            )

    for row in summary.get("submit_sites", [])[:20]:
        yield f"- GPU submit {row['submit_id']} · {row['function']}"

    for row in summary.get("heap", {}).get("processes", []):
        for stack in row["held_bytes"][:5]:
            chain = " → ".join(stack["frames"])
            yield f"- PID {row['pid']} retains {stack['weight']} bytes · {chain}"

    for name, row in summary.get("heaptrack", {}).items():
        if row["status"] == "unavailable":
            yield f"- {name} unavailable · {row['reason']}"

        for stack in row.get("held_bytes", [])[:5]:
            chain = " → ".join(stack["frames"])
            yield f"- {name} retains {stack['weight']} bytes · {chain}"
