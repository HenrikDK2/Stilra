"""Read proportional and private memory for a private process tree."""

import os
from pathlib import Path

from bench_stats import fields


def memory(proc, status):
    try:
        rollup = fields(proc / "smaps_rollup")
        mappings = (proc / "smaps").read_text().splitlines()
    except PermissionError:
        # Credential agents deliberately disable ptrace and smaps access.
        return {
            "rss": status["VmRSS"],
            "peak_rss": status["VmHWM"],
            "smaps": "permission denied",
        }

    heap = 0
    in_heap = False

    for line in mappings:
        if "-" in line.partition(" ")[0]:
            in_heap = line.endswith("[heap]")
        elif in_heap and line.startswith("Pss:"):
            heap += int(line.split()[1])

    drm = {}

    for fd in (proc / "fdinfo").iterdir():
        try:
            data = fd.read_text().splitlines()
        except FileNotFoundError:
            continue

        client = next((line.split()[1] for line in data if line.startswith("drm-client-id:")), None)

        if client is not None:
            drm[client] = sorted(line for line in data if line.startswith("drm-resident-"))

    return {
        "pss": rollup["Pss"],
        "uss": rollup["Private_Clean"] + rollup["Private_Dirty"],
        "rss": rollup["Rss"],
        "peak_rss": status["VmHWM"],
        "anon_pss": rollup["Pss_Anon"],
        "file_pss": rollup["Pss_File"],
        "shmem_pss": rollup["Pss_Shmem"],
        "heap_pss": heap,
        "drm_fdinfo": drm,
    }


def snapshot(roots, components):
    processes = {}
    children = {}
    rows = []

    for proc in Path("/proc").glob("[0-9]*"):
        try:
            status = fields(proc / "status")
        except FileNotFoundError:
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
            name = Path(os.fsdecode(argv[0])).name

            if name in components:
                state = (proc / "stat").read_text().rsplit(")", 1)[1].split()[0]
                arguments = [os.fsdecode(arg) for arg in argv[1:] if arg]
                rows.append(
                    dict(
                        pid=pid, name=name, arguments=arguments, state=state, **memory(proc, status)
                    )
                )
        except (FileNotFoundError, ProcessLookupError):
            # Short-lived helpers may exit before the snapshot.
            continue

    return sorted(rows, key=lambda row: (row["name"], row["pid"]))
