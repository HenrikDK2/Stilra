"""Adapters for the standalone swipe, file manager and panel benchmarks."""

import json
from pathlib import Path
import subprocess as sp
import sys

from bench_stats import stats
from bench_suite import NARROW, WIDE

SCRIPTS = Path(__file__).parent


def swipe_rows(out, release, renderers, count, full, run):
    output = out / "swipe.json"
    command = [
        sys.executable,
        SCRIPTS / "bench_swipe.py",
        release,
        "--output",
        output,
        "--samples",
        str(count),
        "--repeats",
        "1",
        "--stream-rows",
    ]

    if not full:
        command.extend(("--size", WIDE, "--renderer", "software"))
    else:
        for renderer in renderers:
            command.extend(("--renderer", renderer))

    with sp.Popen(command, stdout=sp.PIPE, text=True) as child:
        for line in child.stdout:
            yield dict(json.loads(line), run=run, area="swipe")

        if status := child.wait():
            raise sp.CalledProcessError(status, command)


def app_row(release, count, run, size, area, mode):
    if area == "files":
        arguments = ["--suite", size, mode, str(count)]
    else:
        arguments = ["--suite", str(count), "--size", size]

        if mode == "services":
            arguments.append("--services")

    output = sp.check_output(
        [sys.executable, SCRIPTS / f"bench-{area}", release, *arguments], text=True
    )
    values = json.loads(output.splitlines()[-1])

    if area == "files":
        operation = f"Files scroll ({mode})"
        samples = [round(sample * 1_000_000) for sample in values["scroll"]]
        cpu_ns = round(sum(values["cpu"]) * 1_000_000)
    else:
        operation = f"Panel hover redraw ({mode})"
        samples = values["redraw"]
        cpu_ns = values["cpu"]

    if len(samples) != count:
        raise ValueError(f"{operation}: wrong sample count")

    row = dict(
        operation=operation,
        area=area,
        size=size,
        renderer="software",
        effects="off",
        run=run,
        latency_ns=stats(samples),
        cpu_ns=cpu_ns,
        rss_kib=values["rss"],
        pss_kib=values["pss"],
        wakeups=values.get("wakeups", 0),
        gpu_ns=None,
    )

    return row


def app_rows(out, release, renderers, count, repeats, full, area, first):
    for run in range(first, repeats + 1):
        if area == "swipe":
            yield from swipe_rows(out, release, renderers, count, full, run)
            continue

        sizes = (NARROW, WIDE) if full else (NARROW,)

        if area == "files":
            modes = ("viewport", "redraw", "copy", "reuse") if full else ("viewport",)
        else:
            modes = ("stock", "services") if full else ("stock",)

        for size in sizes:
            for mode in modes:
                yield app_row(release, count, run, size, area, mode)
