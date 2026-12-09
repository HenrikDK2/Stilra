"""Per-process idle probes for the long-running Stilra components (bench-components-idle).

Per process: voluntary context switches per thread (each blocking wait that sleeps is one),
CPU time, PSS/USS with the largest mappings, mapping classes, thread and fd counts, and
`strace -c -f` syscall counts where ptrace is permitted.
"""

import json
import os
from pathlib import Path
import re
import signal
import subprocess as sp
import time

import idle_probe

MIB = 1024
TOP_MAPPINGS = 6


def pids(root):
    """`root` plus every descendant, by walking /proc/<pid>/task/*/children."""
    found, todo = [], [root]

    while todo:
        pid = todo.pop()
        found.append(pid)

        try:
            for task in Path(f"/proc/{pid}/task").iterdir():
                todo += [int(child) for child in (task / "children").read_text().split()]
        except OSError:
            pass

    return found


def label(pid):
    """`comm` plus the argument flags that tell instances of one binary apart."""
    try:
        comm = Path(f"/proc/{pid}/comm").read_text().strip()
        args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[1:]
    except OSError:
        return None

    known = (b"--network", b"--keyring", b"--watch", b"--file-chooser-portal")
    flags = [a.decode() for a in args if a in known]

    return " ".join([comm, *flags])


def threads(pid):
    """tid -> (comm, voluntary switches, cpu ticks)."""
    result = {}

    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            status = idle_probe.fields(task / "status")
            comm = (task / "comm").read_text().strip()
            stat = (task / "stat").read_text()
            words = stat[stat.rindex(")") + 2 :].split()
            result[int(task.name)] = (
                comm,
                status["voluntary_ctxt_switches"],
                int(words[idle_probe.UTIME]) + int(words[idle_probe.STIME]),
            )
        except OSError:
            continue

    return result


def mappings(pid):
    """Largest mappings by PSS: (kB, name); anonymous ones are grouped as `[anon]`."""
    totals, name = {}, None

    for text in Path(f"/proc/{pid}/smaps").read_text().splitlines():
        head, _, rest = text.partition(" ")

        if "-" in head and ":" not in head:
            parts = rest.split(None, 4)
            name = parts[4].removesuffix(" (deleted)") if len(parts) == 5 else "[anon]"
        elif head == "Pss:" and name is not None:
            totals[name] = totals.get(name, 0) + int(rest.split()[0])

    return sorted(((kib, key) for key, kib in totals.items()), reverse=True)[:TOP_MAPPINGS]


def memory(pid):
    rollup = idle_probe.fields(f"/proc/{pid}/smaps_rollup")

    return dict(
        pss=rollup["Pss"] / MIB,
        uss=(rollup["Private_Clean"] + rollup["Private_Dirty"]) / MIB,
        anon=rollup.get("Pss_Anon", 0) / MIB,
        classes={k: v for k, v in idle_probe.classes(pid).items() if v and k not in ("rss", "pss")},
        top=[(kib / MIB, name) for kib, name in mappings(pid)],
        fds=len(list(Path(f"/proc/{pid}/fd").iterdir())),
    )


def sample(pids_, seconds):
    """Wake and CPU rates per process and thread over `seconds`, plus memory at the end."""
    before = {pid: threads(pid) for pid in pids_}
    start = time.monotonic()
    time.sleep(seconds)
    elapsed = time.monotonic() - start
    result = {}

    for pid in pids_:
        after = threads(pid)
        rows = {}

        for tid, (comm, wakes, ticks) in after.items():
            old = before[pid].get(tid, (comm, 0, 0))
            rows[tid] = dict(
                comm=comm,
                wakes=(wakes - old[1]) / elapsed,
                cpu=100 * (ticks - old[2]) / idle_probe.TICKS / elapsed,
            )

        result[pid] = dict(
            wakes=sum(row["wakes"] for row in rows.values()),
            cpu=sum(row["cpu"] for row in rows.values()),
            threads=len(after),
            thread_names=sorted(comm for comm, _, _ in after.values()),
            busy={t: r for t, r in rows.items() if r["wakes"] >= 0.2},
            **memory(pid),
        )

    return result


def raw(names, seconds, directory):
    """Timestamped `strace -f -tt` log per process in `directory`, for wake-source analysis."""
    directory.mkdir(parents=True, exist_ok=True)
    runs = [
        sp.Popen(
            [
                "strace",
                "-f",
                "-tt",
                "-s",
                "96",
                "-p",
                str(pid),
                "-o",
                str(directory / f"{pid}-{name.replace(' ', '_')}.txt"),
            ],
            stderr=sp.DEVNULL,
        )
        for pid, name in names.items()
    ]
    time.sleep(seconds)

    for run in runs:
        run.send_signal(signal.SIGINT)
        run.wait()


def strace(pids_, seconds):
    """Syscalls per second per process from `strace -c -f`; None when ptrace is refused."""
    result = {}
    runs = {}

    for pid in pids_:
        out = Path(f"/tmp/strace-{os.getpid()}-{pid}.txt")
        runs[pid] = (
            sp.Popen(
                ["strace", "-c", "-f", "-p", str(pid), "-o", str(out)],
                stderr=sp.DEVNULL,
                stdout=sp.DEVNULL,
            ),
            out,
        )

    time.sleep(seconds)

    for pid, (proc, out) in runs.items():
        proc.send_signal(signal.SIGINT)
        proc.wait()
        counts = {}

        if out.exists():
            for text in out.read_text().splitlines():
                words = text.split()

                if len(words) >= 5 and re.fullmatch(r"\d+", words[3]) and words[-1].isalpha():
                    counts[words[-1]] = int(words[3]) / seconds
                elif len(words) >= 4 and words[-1] == "total":
                    pass

            out.unlink()

        result[pid] = dict(sorted(counts.items(), key=lambda kv: -kv[1])[:5]) if counts else None

    return result


def table(names, rows, calls):
    """One line per process: wakes/s, cpu, PSS/USS, threads, fds, top syscalls."""
    lines = [
        "| process | wakes/s | cpu % | PSS MiB | USS MiB | threads | fds | busy threads |"
        " syscalls/s |",
        "|---|---|---|---|---|---|---|---|---|",
    ]

    for pid, name in names.items():
        row = rows[pid]
        busy = ", ".join(f"{t['comm']}:{t['wakes']:.1f}" for t in row["busy"].values())
        top = ", ".join(f"{k}:{v:.1f}" for k, v in (calls.get(pid) or {}).items())
        lines.append(
            f"| {name} | {row['wakes']:.2f} | {row['cpu']:.3f} | {row['pss']:.1f} | "
            f"{row['uss']:.1f} | {row['threads']} | {row['fds']} | {busy} | {top} |"
        )

    return "\n".join(lines)


def detail(names, rows):
    """Largest mappings per process (RAM holders)."""
    out = []

    for pid, name in names.items():
        classes = ", ".join(f"{k} {v:.1f}" for k, v in rows[pid]["classes"].items())
        out.append(f"{name}: {classes}; threads {','.join(rows[pid]['thread_names'])}")
        out += [f"    {kib:7.2f} MiB  {path}" for kib, path in rows[pid]["top"]]

    return "\n".join(out)


def save(path, names, rows, calls):
    path.write_text(
        json.dumps({names[p]: {**rows[p], "syscalls": calls.get(p)} for p in names}, indent=1)
    )
