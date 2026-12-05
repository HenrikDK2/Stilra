"""Collect repeat-based Stage 2 baselines in private headless sessions."""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import subprocess as sp
import sys
import tempfile
import time
from unittest.mock import patch

sys.dont_write_bytecode = True
import bench_paths  # noqa: F401
from bench_build import build_snapshot, snapshot_argument
from bench_deadline import claim_timed, phase
from bench_report import hostname_hash
from bench_slot import ACTIVE
from bench_stats import counters, fields, stats
import bench_session as bench
from desktop import keys, resize
from desktop_commit import client_frames, client_frames_scaled
from desktop_core import EFFECTS, OUTPUT_SIZES
from desktop_zero_copy import game_fixed_input, game_latency, gpu_steps

SAMPLES = 1000
REPEATS = 3
IDLE_SETTLE_SECONDS = 0.1
IDLE_SECONDS = 2
DIRECTORY = Path("docs/benchmarks")


def gpu_time(pid):
    """Total DRM engine ns, counting each client/engine pair once."""
    engines = {}

    for path in Path(f"/proc/{pid}/fdinfo").iterdir():
        try:
            data = dict(line.split(":", 1) for line in path.read_text().splitlines() if ":" in line)
        except (FileNotFoundError, PermissionError):
            continue

        if "drm-client-id" not in data:
            continue

        for key, value in data.items():
            if key.startswith("drm-engine-") and value.endswith(" ns"):
                identity = (data.get("drm-pdev"), data["drm-client-id"], key)
                engines[identity] = int(value.split()[0])

    return engines


class ResourceWindow:
    """Measure compositor counters at the workload boundary, outside latency samples."""

    def observe(self, pid, edge):
        cpu = counters(pid)
        gpu = gpu_time(pid)

        if edge == "start":
            self.before = cpu
            self.gpu_before = gpu
            return

        memory = fields(Path(f"/proc/{pid}/smaps_rollup"))
        gpu_ns = None

        if gpu and gpu.keys() == self.gpu_before.keys():
            delta = [gpu[key] - self.gpu_before[key] for key in gpu]

            if min(delta) >= 0:
                gpu_ns = sum(delta)

        self.metrics = {
            "cpu_ns": cpu.cpu_ns - self.before.cpu_ns,
            "rss_kib": memory["Rss"],
            "pss_kib": memory["Pss"],
            "wakeups": cpu.voluntary_switches - self.before.voluntary_switches,
            "gpu_ns": gpu_ns,
        }

    def workload(self, scenario, count):
        token = bench.resource_observer.set(self.observe)

        try:
            return scenario(count)
        finally:
            bench.resource_observer.reset(token)


def idle(_count):
    """Measure a settled, mapped client with no input or updates."""
    with bench.session() as session:
        client = session.process([session.bench, "surface", "ready-keys"], stdout=sp.PIPE)
        bench.receive(client, "shown")
        # The first callback can reach the client before startup has drained.
        session.mark("idle-gap")
        time.sleep(IDLE_SETTLE_SECONDS)
        bench.resource_observer.get()(session.wm.pid, "start")
        session.mark("measured")
        time.sleep(IDLE_SECONDS)
        session.finish()

    return {"Idle": []}


def game(count):
    return game_latency(count, direct=True, kms=True)


def game_loaded(count):
    return game_latency(count, direct=True, kms=True, load=True)


def game_fixed(count):
    return game_latency(count, direct=True, kms="clock")


def game_fixed_loaded(count):
    return game_latency(count, direct=True, kms="clock", load=True)


def game_input_idle(count):
    return game_fixed_input(count, load=False)


def game_input_cell(count):
    return game_fixed_input(count, load=False, damage="cell")


def game_input_cell_loaded(count):
    return game_fixed_input(count, damage="cell")


def workloads(renderer):
    yield idle, "off"
    yield client_frames, "off"
    yield client_frames, "on"
    yield client_frames_scaled, "off"

    if renderer == "software":
        yield keys, "off"
        yield resize, "off"
        yield resize, "on"
        yield game, "off"
        yield game_loaded, "off"

    yield game_fixed, "off"
    yield game_fixed_loaded, "off"
    yield game_fixed_input, "off"
    yield game_input_idle, "off"
    yield game_input_cell, "off"
    yield game_input_cell_loaded, "off"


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


def measure(config, renderers, count, repeats, only, first=1):
    for run in range(first, repeats + 1):
        for size in OUTPUT_SIZES:
            bench.SIZE = size

            for renderer in renderers:
                os.environ["WM_BENCH_RENDERER"] = renderer

                for scenario, effects in workloads(renderer):
                    if only and scenario.__name__ not in only:
                        continue

                    print(
                        f"{run}/{repeats} {size} {renderer} {scenario.__name__} {effects}",
                        file=sys.stderr,
                        flush=True,
                    )
                    config.write_text(EFFECTS if effects == "on" else "")
                    window = ResourceWindow()

                    with phase("row"):
                        results = window.workload(scenario, count)

                    for operation, samples in results.items():
                        if scenario is not idle and (len(samples) != count or min(samples) < 0):
                            raise ValueError(f"{operation}: invalid sample count or latency")

                        yield dict(
                            operation=operation,
                            size=size,
                            renderer=renderer,
                            effects=effects,
                            run=run,
                            latency_ns=stats(samples) if samples else None,
                            **window.metrics,
                        )


def capture_rows(out, snapshot, renderers, count, repeats, only, gpu_dmabuf, first=1):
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

    with patch.dict(os.environ, environment, clear=True):
        if gpu_dmabuf:
            return list(measure_gpu(config, count, repeats))

        return list(measure(config, renderers, count, repeats, only, first=first))


def make_report(snapshot, renderers, count, repeats, rows):
    machine = dict(
        host=hostname_hash(), kernel=platform.release(), cpus=sorted(os.sched_getaffinity(0))
    )
    return dict(
        schema=1,
        revision=snapshot.revision(),
        machine=machine,
        recorded_at=datetime.now(timezone.utc).isoformat(),
        samples=count,
        repeats=repeats,
        renderers=renderers,
        rows=rows,
        binary_bytes=(snapshot.directory / "wm").stat().st_size,
        binaries_sha256=snapshot.binary_hashes(),
    )


def paired_reports(out, releases, renderers):
    """Snapshot each release once and alternate full Stage 2 repeats on one slot."""
    directories = [out / side for side in ("a", "b")]
    snapshots = []

    with phase("prepare A/B binaries"):
        for directory, release in zip(directories, releases):
            directory.mkdir()
            snapshots.append(build_snapshot(directory, release=release))

    claim_stage2()
    rows = [[], []]

    for run in range(1, REPEATS + 1):
        order = (0, 1) if run % 2 else (1, 0)

        for side in order:
            print(f"bench side {'AB'[side]}, repeat {run}/{REPEATS}", file=sys.stderr, flush=True)
            rows[side].extend(
                capture_rows(
                    directories[side],
                    snapshots[side],
                    renderers,
                    SAMPLES,
                    run,
                    None,
                    False,
                    first=run,
                )
            )

    return [
        make_report(snapshot, renderers, SAMPLES, REPEATS, results)
        for snapshot, results in zip(snapshots, rows)
    ]


def claim_stage2():
    os.sched_setaffinity(0, os.sched_getaffinity(0) - {0, 8})
    claim_timed()

    if os.environ.get(ACTIVE) in (None, "none"):
        sys.exit("Stage 2 benchmarks require a pinned CPU slot")


def main():
    parser = argparse.ArgumentParser(
        prog="just bench-stage2",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="Examples: just bench-stage2 --software-only --smoke --output /tmp/stage2.json",
    )
    parser.add_argument("--output", type=Path)
    snapshot_argument(parser)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--software-only", action="store_true")
    group.add_argument("--gpu-dmabuf", action="store_true", help="render-node DMA-BUF supplement")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument(
        "--input-trace", action="store_true", help="trace key queue, flush and latch"
    )
    scenarios = sorted({scenario.__name__ for scenario, _ in workloads("software")})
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
    count, repeats = (8, 1) if args.smoke else (SAMPLES, REPEATS)
    suffix = "-software" if args.software_only else ""

    if args.gpu_dmabuf:
        if args.only:
            parser.error("--only cannot be used with --gpu-dmabuf")

        renderers = ["vulkan"]
        suffix = "-gpu-dmabuf"

    if args.smoke:
        suffix += "-smoke"

    destination = args.output or DIRECTORY / f"stage2-{hostname_hash()}{suffix}.json"

    if args.only and args.output is None:
        parser.error("--only requires --output for the partial report")

    with tempfile.TemporaryDirectory() as directory:
        out = Path(directory)
        os.sched_setaffinity(0, os.sched_getaffinity(0) - {0, 8})
        snapshot = build_snapshot(out, input_trace=args.input_trace, release=args.release_dir)
        claim_stage2()
        rows = capture_rows(out, snapshot, renderers, count, repeats, args.only, args.gpu_dmabuf)
        result = make_report(snapshot, renderers, count, repeats, rows)

    with tempfile.NamedTemporaryFile(mode="w", dir=destination.parent, delete=False) as report:
        json.dump(result, report, indent=2, allow_nan=False)
        report.write("\n")

    Path(report.name).replace(destination)
    print(destination, file=sys.stderr)


if __name__ == "__main__":
    main()
