"""Adapters for the standalone swipe, file manager and panel benchmarks."""

import json
from pathlib import Path
import subprocess as sp
import sys

from bench_stats import stats
from bench_sizes import NARROW, WIDE, output_sizes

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

        for size in output_sizes():
            command.extend(("--size", size))

    with sp.Popen(command, stdout=sp.PIPE, text=True) as child:
        for line in child.stdout:
            yield dict(json.loads(line), run=run, area="swipe")

        if status := child.wait():
            raise sp.CalledProcessError(status, command)


def app_mode_rows(release, count, run, size, area, mode):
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

    common = dict(
        area=area,
        size=size,
        renderer="software",
        effects="off",
        run=run,
        gpu_ns=None,
    )

    def row(operation, samples, cpu_ns=None, resources=False, **extra):
        if len(samples) != count:
            raise ValueError(f"{operation}: wrong sample count")

        return dict(
            common,
            operation=f"{operation} ({mode})",
            latency_ns=stats(samples),
            cpu_ns=cpu_ns,
            rss_kib=values["rss"] if resources else None,
            pss_kib=values["pss"] if resources else None,
            wakeups=values["wakeups"] if resources else None,
            **extra,
        )

    if area == "files":
        yield row(
            "Files scroll",
            [round(sample * 1_000_000) for sample in values["scroll"]],
            round(sum(values["cpu"]) * 1_000_000),
            resources=True,
            checksum=values["checksum"],
        )
        yield row(
            "Files scroll input to present",
            values["present"],
            round(sum(values["wm_cpu"]) * 1_000_000),
        )
    else:
        yield row("Panel hover redraw", values["redraw"], values["cpu"], resources=True)
        yield row("Panel drawer open", values["drawer_open"], values["drawer_cpu"])
        yield row("Panel drawer close", values["drawer_close"])
        yield row("Panel tooltip open", values["popup"], values["popup_cpu"])
        yield row("Panel tooltip close", values["popup_close"])


def app_rows(out, release, renderers, count, repeats, full, area, first):
    for run in range(first, repeats + 1):
        if area == "swipe":
            yield from swipe_rows(out, release, renderers, count, full, run)
            continue

        sizes = output_sizes((NARROW, WIDE) if full else (NARROW,)) or output_sizes()

        if area == "files":
            modes = ("viewport", "redraw", "copy", "reuse") if full else ("viewport",)
        else:
            modes = ("stock", "services") if full else ("stock",)

        for size in sizes:
            checksums = {}

            for mode in modes:
                for row in app_mode_rows(release, count, run, size, area, mode):
                    if "checksum" in row:
                        checksums[mode] = row["checksum"]

                    yield row

            if area == "files":
                if len(set(checksums.values())) != 1 or None in checksums.values():
                    raise ValueError(f"{size}: Files scroll pixels differ by mode: {checksums}")

                yield from thumbnail_rows(release, size, run)


def thumbnail_rows(release, size, run):
    output = sp.check_output(
        [sys.executable, SCRIPTS / "bench-files", release, "--thumbnails", size], text=True
    )

    for line in output.splitlines():
        report = json.loads(line)
        yield dict(
            operation=f"Files thumbnail decode ({report['cache']})",
            area="files",
            size=size,
            renderer="software",
            effects="off",
            run=run,
            latency_ns=stats(report["samples"]),
            presented_fill_ms=report["presented_fill_ms"],
            checksum=report["checksum"],
            cpu_ns=round(report["client_cpu_ms"] * 1_000_000),
            pss_kib=report["client_pss_kib"],
            rss_kib=None,
            wakeups=round(report["idle_switches_per_sec"]),
            gpu_ns=None,
        )


def capture_app_rows(release, renderers, count, repeats, first):
    for run in range(first, repeats + 1):
        for size in output_sizes():
            for renderer in renderers:
                for script in ("share-real", "bench-screenshot"):
                    cmd = [sys.executable, SCRIPTS / script, release, "--suite", size, renderer]

                    with sp.Popen([*cmd, str(count)], stdout=sp.PIPE, text=True) as child:
                        for line in child.stdout:
                            yield dict(
                                dict(cpu_ns=None, pss_kib=None, rss_kib=None, wakeups=None)
                                | json.loads(line),
                                run=run,
                                size=size,
                                renderer=renderer,
                                area="capture",
                                effects="off",
                                gpu_ns=None,
                            )

                        if status := child.wait():
                            raise sp.CalledProcessError(status, cmd)
