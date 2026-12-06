"""Time the wallpaper worker kernels separately from Wayland and compositor work."""

import resource
import subprocess as sp

from bench_build import WALLPAPER_KERNELS
from bench_stats import stats
from bench_suite import NARROW, WIDE


def wallpaper_rows(out, snapshot, count, repeats, first):
    fixtures = out.parent / "component-fixtures"
    fixtures.mkdir(exist_ok=True)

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
                before = resource.getrusage(resource.RUSAGE_CHILDREN)
                output = sp.check_output(
                    [snapshot.directory / WALLPAPER_KERNELS, operation, str(count), image],
                    text=True,
                    timeout=30 + count // 4,
                )
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                samples = [int(value) for value in output.splitlines()]

                if len(samples) != count:
                    raise ValueError(f"{title}: wrong sample count")

                cpu_seconds = after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime
                yield dict(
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
