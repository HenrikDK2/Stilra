"""Isolate component worker and service model costs from the compositor."""

import resource
import subprocess as sp

from bench_build import MPRIS_EVENTS, WALLPAPER_KERNELS
from bench_stats import stats
from bench_suite import NARROW, WIDE


def wallpaper_rows(out, snapshot, count, repeats, first):
    fixtures = out.parent / "component-fixtures"
    fixtures.mkdir(exist_ok=True)
    resample_source = fixtures / "1280x720.ppm"

    if not resample_source.exists():
        sp.run([snapshot.wm_bench, "wallpaper", "1280x720", "29", resample_source], check=True)

    for size in (NARROW, WIDE):
        image = fixtures / f"{size}.ppm"

        if not image.exists():
            sp.run([snapshot.wm_bench, "wallpaper", size, "29", image], check=True)

        for run in range(first, repeats + 1):
            for operation, title in (
                ("decode", "Wallpaper PPM decode"),
                ("scale", "Wallpaper native-size placement"),
                ("slide", "Wallpaper first slide paint"),
            ):
                yield process_row(
                    title,
                    size,
                    run,
                    count,
                    [snapshot.directory / WALLPAPER_KERNELS, operation, str(count), image],
                )

            yield process_row(
                "Wallpaper fill resampling",
                size,
                run,
                count,
                [
                    snapshot.directory / WALLPAPER_KERNELS,
                    "resample",
                    str(count),
                    resample_source,
                    size,
                ],
            )


def mpris_rows(snapshot, count, repeats, first):
    for run in range(first, repeats + 1):
        for operation, title in (
            ("repeat", "MPRIS repeat metadata"),
            ("change", "MPRIS changed title"),
        ):
            yield process_row(
                title,
                "headless",
                run,
                count,
                [snapshot.directory / MPRIS_EVENTS, operation, str(count)],
            )


def process_row(title, size, run, count, command):
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    output = sp.check_output(command, text=True, timeout=30 + count // 4)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    samples = [int(value) for value in output.splitlines()]

    if len(samples) != count:
        raise ValueError(f"{title}: wrong sample count")

    cpu_seconds = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime

    return dict(
        operation=title,
        area="components",
        size=size,
        renderer="client",
        effects="off",
        run=run,
        latency_ns=stats(samples),
        cpu_ns=round(cpu_seconds * 1e9),
        rss_kib=None,
        pss_kib=None,
        wakeups=None,
        gpu_ns=None,
    )
