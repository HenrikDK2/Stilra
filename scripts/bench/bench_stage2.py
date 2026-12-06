"""Collect repeat-based Stage 2 baselines in private headless sessions."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
from unittest.mock import patch

sys.dont_write_bytecode = True
import bench_paths  # noqa: F401
from bench_build import build_snapshot, git_revision, snapshot_argument
from bench_deadline import claim_timed, phase
from bench_report import hostname_hash, make_stage2_report as make_report, record_rows, write_report
from bench_slot import ACTIVE
from bench_stats import stats
from bench_resources import ResourceWindow as ResourceWindow
from bench_area_apps import app_rows
from bench_components import wallpaper_rows
from bench_suite import (
    DEFAULT_GAME_ROWS,
    EXTERNAL_AREAS,
    GPU_GAME_WORKLOADS,
    MINIMAL_SAMPLES,
    STARTUP_SAMPLES,
    area_arguments,
    cold_start,
    idle,
    scenario_names,
    selected_workloads,
    short_idle,
    xwayland_idle,
)
import bench_session as bench
from desktop_core import EFFECTS, OUTPUT_SIZES
from desktop_zero_copy import gpu_steps

SAMPLES = 1000
REPEATS = 3
DIRECTORY = Path("docs/benchmarks")


def measure_gpu(config, count, repeats):
    config.write_text("")
    os.environ.update(WM_BENCH_RENDERER="vulkan", WM_VK_RENDER_NODE="/dev/dri/renderD128")
    os.environ.pop("WM_COPY_FLOW_NODE", None)
    operations = (
        ("DMA-BUF fresh texture step->callback", dict(damage="full", reimport=True)),
        ("DMA-BUF cached texture 25% update step->callback", dict(damage="25%")),
        ("DMA-BUF primary plane planner", dict(damage="full", plane="primary")),
        ("DMA-BUF overlay plane planner", dict(damage="full", plane="overlay")),
    )

    for run in range(1, repeats + 1):
        for size in OUTPUT_SIZES:
            bench.SIZE = size

            for operation, options in operations:
                print(f"{run}/{repeats} {size} {operation}", file=sys.stderr, flush=True)
                window = ResourceWindow()

                with phase("row"):
                    samples, fences = window.workload(lambda n: gpu_steps(n, **options), count)

                yield dict(
                    operation=operation,
                    size=size,
                    renderer="vulkan",
                    effects="off",
                    run=run,
                    latency_ns=stats(samples),
                    gpu_record_to_fence_ns=stats(fences) if fences else None,
                    **window.metrics,
                )


def measure(config, renderers, count, repeats, only, full, area, first):
    for run in range(first, repeats + 1):
        for size in OUTPUT_SIZES:
            bench.SIZE = size

            for renderer in renderers:
                os.environ["WM_BENCH_RENDERER"] = renderer

                for scenario, effects, owner in selected_workloads(
                    size, renderer, full, area, only
                ):
                    print(
                        f"{run}/{repeats} {size} {renderer} {scenario.__name__} {effects}",
                        file=sys.stderr,
                        flush=True,
                    )
                    config.write_text(EFFECTS if effects == "on" else "")
                    window = ResourceWindow()

                    environment = {}

                    if scenario in GPU_GAME_WORKLOADS or not (
                        full or only or owner in ("idle", "effects", "startup", "components")
                    ):
                        environment["WM_BENCH_WALLPAPER"] = "synthetic-none"

                    with phase("row"), patch.dict(os.environ, environment):
                        results = window.workload(scenario, count)

                    for operation, samples in results.items():
                        expected = STARTUP_SAMPLES if scenario is cold_start else count

                        if operation.endswith(("CPU/frame", "CPU/event")) or operation == (
                            "Xwayland cold connect/frame"
                        ):
                            expected = 1

                        if scenario not in (idle, short_idle, xwayland_idle) and (
                            len(samples) != expected or min(samples) < 0
                        ):
                            raise ValueError(f"{operation}: invalid sample count or latency")

                        if owner == "game" and not (full or only or operation in DEFAULT_GAME_ROWS):
                            continue

                        extra = {}

                        if operation.startswith("Fixed game flip interval"):
                            extra["missed"] = sum(gap > 8_334_000 for gap in samples)

                        yield dict(
                            operation=operation,
                            area=owner,
                            size=size,
                            renderer=renderer,
                            effects=effects,
                            run=run,
                            latency_ns=stats(samples) if samples else None,
                            **window.metrics,
                            **extra,
                        )


def capture_rows(
    out,
    snapshot,
    renderers,
    count,
    repeats,
    only=None,
    gpu_dmabuf=False,
    *,
    full=False,
    area=None,
    first=1,
):
    environment = {
        key: value
        for key, value in os.environ.items()
        if not key.startswith("WM_BENCH_") or key == "WM_BENCH_PHASES"
    }
    config = out / "config"
    environment.update(
        WM_BENCH_EXE=str(snapshot.wm_bench),
        WM_BENCH_CONFIG=str(config),
        WM_BENCH_COMPOSE="1",
        WM_BENCH_WALLPAPER_CACHE=str(out / "wallpapers"),
    )

    if area in EXTERNAL_AREAS:
        yield from app_rows(out, snapshot.directory, renderers, count, repeats, full, area, first)
        return

    with patch.dict(os.environ, environment, clear=True):
        if gpu_dmabuf:
            yield from measure_gpu(config, count, repeats)
        else:
            yield from measure(config, renderers, count, repeats, only, full, area, first)

        if area == "components":
            yield from wallpaper_rows(out, snapshot, count, repeats, first)


def paired_reports(
    out, releases, renderers, *, full=False, area=None, repeats=REPEATS, count=None, only=None
):
    """Snapshot each release once and alternate Stage 2 repeats on one slot."""
    count = count or (SAMPLES if full else MINIMAL_SAMPLES)
    directories = [out / side for side in ("a", "b")]
    snapshots = []

    with phase("prepare A/B binaries"):
        for directory, release in zip(directories, releases):
            directory.mkdir()
            snapshots.append(build_snapshot(directory, release=release, area=area))

    claim_stage2()
    rows = [[], []]

    for run in range(1, repeats + 1):
        order = (0, 1) if run % 2 else (1, 0)

        for side in order:
            print(f"bench side {'AB'[side]}, repeat {run}/{repeats}", file=sys.stderr, flush=True)
            rows[side].extend(
                capture_rows(
                    directories[side],
                    snapshots[side],
                    renderers,
                    count,
                    run,
                    only=only,
                    full=full,
                    area=area,
                    first=run,
                )
            )

    return [
        make_report(snapshot, renderers, count, repeats, results, expanded=bool(full or only))
        for snapshot, results in zip(snapshots, rows)
    ]


def claim_stage2():
    os.sched_setaffinity(0, os.sched_getaffinity(0) - {0, 8})

    if not os.environ.get(ACTIVE):
        claim_timed()

    if os.environ.get(ACTIVE) in (None, "none"):
        sys.exit("Stage 2 benchmarks require a pinned CPU slot")


def run_sandboxed(destination):
    # Keep the host slot lock alive while the isolated child inherits the pin.
    claim_stage2()
    target = Path(".target")
    target.mkdir(exist_ok=True)
    env = os.environ | {"WM_BENCH_REVISION": git_revision()}

    directory = Path(tempfile.mkdtemp(prefix="stage2-", dir=target))
    report = directory / "stage2.json"
    published = False

    try:
        status = sp.call(
            [
                "scripts/dev/sandbox",
                sys.executable,
                __file__,
                *sys.argv[1:],
                "--keep-checkpoint",
                "--output",
                report,
            ],
            env=env,
        )

        if not status:
            write_report(destination, json.loads(report.read_text()))
            published = True

        return status
    finally:
        checkpoints = list(directory.glob("*.partial.jsonl"))

        if published or not checkpoints:
            shutil.rmtree(directory)
        else:
            for checkpoint in checkpoints:
                print(f"Stage 2 checkpoint retained at {checkpoint}", file=sys.stderr)


def main(*, sandbox=False):
    parser = argparse.ArgumentParser(
        prog="just bench-stage2",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="Examples: just bench-stage2 --software-only --smoke --output /tmp/stage2.json",
    )
    area_arguments(parser)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--keep-checkpoint", action="store_true", help=argparse.SUPPRESS)
    snapshot_argument(parser)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--software-only", action="store_true")
    group.add_argument("--gpu-dmabuf", action="store_true", help="render-node DMA-BUF supplement")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument(
        "--input-trace", action="store_true", help="trace key queue, flush and latch"
    )
    scenarios = scenario_names()
    parser.add_argument(
        "--only",
        action="append",
        choices=scenarios,
        metavar="SCENARIO",
        help=f"repeatable, requires --output. Choices: {', '.join(scenarios)}",
    )
    args = parser.parse_args()

    if args.input_trace and args.release_dir is not None:
        parser.error("--input-trace builds its own release and cannot use --release-dir")

    renderers = ["software"] if args.software_only else ["software", "vulkan"]
    expanded = args.full or args.only or args.gpu_dmabuf
    count, repeats = (8, 1) if args.smoke else (SAMPLES if expanded else MINIMAL_SAMPLES, REPEATS)
    suffix = "-software" if args.software_only else ""

    if args.gpu_dmabuf:
        if args.only:
            parser.error("--only cannot be used with --gpu-dmabuf")

        renderers = ["vulkan"]
        suffix = "-gpu-dmabuf"

    if args.smoke:
        suffix += "-smoke"

    if args.only and args.area:
        if args.area != "game" or set(args.only).difference(scenario_names("game")):
            parser.error("--only with --area requires game workloads and --area game")

    if args.gpu_dmabuf and args.area:
        parser.error("--gpu-dmabuf runs without --area")

    if args.full:
        suffix += "-full"

    if args.area:
        suffix += f"-{args.area}"

    destination = args.output or DIRECTORY / f"stage2-{hostname_hash()}{suffix}.json"

    if args.only and args.output is None:
        parser.error("--only requires --output for the partial report")

    if sandbox:
        return run_sandboxed(destination)

    with tempfile.TemporaryDirectory() as directory:
        out = Path(directory)
        os.sched_setaffinity(0, os.sched_getaffinity(0) - {0, 8})
        snapshot = build_snapshot(
            out, input_trace=args.input_trace, release=args.release_dir, area=args.area
        )
        claim_stage2()
        rows = capture_rows(
            out,
            snapshot,
            renderers,
            count,
            repeats,
            args.only,
            args.gpu_dmabuf,
            full=args.full,
            area=args.area,
        )
        result = make_report(snapshot, renderers, count, repeats, [], expanded=bool(expanded))
        record_rows(destination, result, rows, keep_checkpoint=args.keep_checkpoint)


if __name__ == "__main__":
    sandbox = sys.argv[1:2] == ["--sandbox"]

    if sandbox:
        del sys.argv[1]

    sys.exit(main(sandbox=sandbox))
