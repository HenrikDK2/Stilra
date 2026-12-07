"""Read proportional and private memory for a private process tree."""

from contextlib import contextmanager
import os
from pathlib import Path
from threading import Event, Thread

import bench_paths  # noqa: F401
from bench_stats import fields
from stilra_profile.memory import smaps_fields


def resident(rollup):
    return {
        "pss": rollup["Pss"],
        "private_dirty": rollup["Private_Dirty"],
        "uss": rollup["Private_Clean"] + rollup["Private_Dirty"],
        "rss": rollup["Rss"],
    }


def record_peak(peak, sample):
    for name in ("pss", "private_dirty", "uss", "rss"):
        if name in sample:
            peak[name] = max(peak.get(name, 0), sample[name])


def sample_peak(pid, stop, peak):
    rollup = Path(f"/proc/{pid}/smaps_rollup")

    while True:
        try:
            usage = fields(rollup)
        except (FileNotFoundError, ProcessLookupError):
            return

        record_peak(peak, resident(usage))

        if stop.wait(0.01):
            return


@contextmanager
def process_peak(pid):
    stop = Event()
    peak = {}
    sampler = Thread(target=sample_peak, args=(pid, stop, peak))
    sampler.start()

    try:
        yield peak
    finally:
        stop.set()
        sampler.join()


def sample_tree(roots, components, stop, peaks):
    while True:
        for row in snapshot(roots, components, detailed=False):
            peak = peaks.setdefault(
                row["pid"], dict(pid=row["pid"], name=row["name"], arguments=row["arguments"])
            )
            record_peak(peak, row)
            peak["peak_rss"] = max(peak.get("peak_rss", 0), row["peak_rss"])

        if stop.wait(0.1):
            return


def memory(proc, status, detailed):
    try:
        rollup = fields(proc / "smaps_rollup")
    except PermissionError:
        # Credential agents deliberately disable ptrace and smaps access.
        return {
            "rss": status["VmRSS"],
            "peak_rss": status["VmHWM"],
            "smaps": "permission denied",
        }

    result = resident(rollup) | {"peak_rss": status["VmHWM"]}

    if not detailed:
        return result

    heap = 0
    in_heap = False

    with (proc / "smaps").open() as stream:
        for header, _, value in smaps_fields(stream, ("Pss",)):
            if header is not None:
                in_heap = header[2].endswith("[heap]")
            elif in_heap:
                heap += int(value.split()[0])

    drm = {}

    for fd in (proc / "fdinfo").iterdir():
        try:
            data = fd.read_text().splitlines()
        except FileNotFoundError:
            continue

        client = next((line.split()[1] for line in data if line.startswith("drm-client-id:")), None)

        if client is not None:
            drm[client] = sorted(line for line in data if line.startswith("drm-resident-"))

    return result | {
        "anon_pss": rollup["Pss_Anon"],
        "file_pss": rollup["Pss_File"],
        "shmem_pss": rollup["Pss_Shmem"],
        "heap_pss": heap,
        "drm_fdinfo": drm,
    }


def snapshot(roots, components, *, detailed=True):
    processes = {}
    children = {}
    rows = []

    for proc in Path("/proc").glob("[0-9]*"):
        try:
            status = fields(proc / "status")
        except (FileNotFoundError, ProcessLookupError):
            continue

        pid = int(proc.name)
        processes[pid] = proc, status
        children.setdefault(status["PPid"], []).append(pid)

    pending = list(roots)

    while pending:
        pid = pending.pop()
        pending.extend(children.get(pid, ()))

        if pid not in processes:
            continue

        proc, status = processes[pid]

        if "VmRSS" not in status:
            continue

        try:
            argv = (proc / "cmdline").read_bytes().split(b"\0")
            name = Path(os.fsdecode(argv[0])).name.removeprefix(".").removesuffix("-wrapped")

            if name in components:
                state = (proc / "stat").read_text().rsplit(")", 1)[1].split()[0]
                arguments = [os.fsdecode(arg) for arg in argv[1:] if arg]
                rows.append(
                    dict(
                        pid=pid,
                        name=name,
                        arguments=arguments,
                        state=state,
                        **memory(proc, status, detailed),
                    )
                )
        except (FileNotFoundError, ProcessLookupError):
            # Short-lived helpers may exit before the snapshot.
            continue

    return sorted(rows, key=lambda row: (row["name"], row["pid"]))
