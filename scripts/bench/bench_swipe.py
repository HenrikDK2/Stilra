"""Measure live touchpad preview on private 120 Hz outputs with a committing client."""

import argparse
import json
import os
from pathlib import Path
import platform
import subprocess as sp
import sys
import time

sys.dont_write_bytecode = True
import bench_paths  # noqa: F401
from bench_deadline import scenario_deadline
from bench_report import hostname_hash
from bench_stage2 import ResourceWindow
from bench_stats import stats
from flow_session import BIN, line, scratch, session
from input_devices import Pad
from layout_flow import BG

REFRESH = 120
PERIOD = 1_000_000_000 // REFRESH
SIZES = ("1920x1080", "5120x1440")
RENDERERS = ("software", "vulkan")


def drive(pad, count):
    """Keep the offset negative and moving, without switching workspaces."""
    fingers = (300, 500, 700)
    start = time.monotonic_ns()
    pad.down(start // 1000, *[(slot, x, 300) for slot, x in enumerate(fingers)])

    for index in range(count):
        deadline = start + (index + 1) * PERIOD // 2
        delay = deadline - time.monotonic_ns()

        if delay > 0:
            time.sleep(delay / 1e9)

        if index < 3:
            offset = 40 * (index + 1)
        else:
            offset = 120 + abs((index - 3) % 200 - 100)

        pad.move(deadline // 1000, *[(slot, x - offset, 300) for slot, x in enumerate(fingers)])

    return start


def record(binary, size, renderer, samples):
    with scratch() as directory:
        fifo = directory / "touchpad"
        os.mkfifo(fifo)
        env = {"WM_TEST_EVDEV": f"touchpad:Test Touchpad:{fifo}", "WM_BENCH_COMPOSE": "1"}
        options = (
            "--size",
            size,
            "--renderer",
            renderer,
            "--refresh",
            str(REFRESH),
            "--trace-events",
            "65536",
        )

        with session(*options, env=env, config="", wm=binary) as display:
            client = display.process(
                [BIN / "wm-bench", "surface", "gated", "1"],
                env={"WM_BENCH_SIZE": size, "WM_BENCH_CONTENT": "video"},
                stdin=sp.PIPE,
                stdout=sp.PIPE,
                stderr=sp.DEVNULL,
            )
            client.stdin.write(b"start\n")
            client.stdin.flush()
            line(client.stdout, rb"^1 frames$")
            pad = Pad(fifo)
            display.stack.callback(pad.close)
            window = ResourceWindow()
            window.observe(display.wm.pid, "start")
            # Keep sending at touchpad rate through missed flips on wide outputs.
            periods = samples

            if size != SIZES[0]:
                minimum = 8 * REFRESH if renderer == "software" else REFRESH
                periods = max(minimum, samples * 2)

            start = drive(pad, (periods + 20) * 2)
            end = time.monotonic_ns()
            window.observe(display.wm.pid, "end")
            width, height = map(int, size.split("x"))
            display.frame((width - 64, height // 2, BG))
            pad.up(end // 1000, 0, 1, 2)
            display.finish()
            trace = (display.path / "trace").read_text().splitlines()

    rows = [row.split() for row in trace]

    return [row for row in rows if start + 5 * PERIOD <= int(row[0]) < end], window.metrics


def summarize(rows, resources, size, renderer, run, samples):
    frames = [int(stamp) for stamp, event, *_ in rows if event == "frame"]
    gaps = [b - a for a, b in zip(frames, frames[1:])][:samples]
    compose = [int(row[2]) for row in rows if row[1] == "compose-ns"][:samples]
    gpu = [int(row[2]) for row in rows if row[1] == "gpu-compose-ns"][:samples]
    assert len(gaps) == len(compose) == samples, (size, renderer, len(gaps), len(compose))

    if renderer == "vulkan":
        assert len(gpu) == samples, (size, renderer, len(gpu))

    missed = sum(max(0, (gap + PERIOD // 2) // PERIOD - 1) for gap in gaps)
    common = dict(size=size, renderer=renderer, effects="default", run=run)
    # Resource totals belong to only one row, so the round counts them once.
    latency_only = dict.fromkeys(resources, 0) | {"gpu_ns": None}
    result = [
        dict(
            common,
            operation="Swipe compose",
            latency_ns=stats(compose),
            cpu_ns_per_frame=resources["cpu_ns"] // len(frames),
            **resources,
        ),
        dict(
            common,
            operation="Swipe frame gap",
            latency_ns=stats(gaps),
            missed=missed,
            **latency_only,
        ),
    ]

    if gpu:
        result.append(
            dict(common, operation="Swipe record to fence", latency_ns=stats(gpu), **latency_only)
        )

    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path)
    parser.add_argument("--binary", type=Path, action="append")
    parser.add_argument("--output", type=Path, action="append", required=True)
    parser.add_argument("--samples", type=int, default=1000)
    parser.add_argument("--repeats", type=int, default=8)
    parser.add_argument("--size", choices=SIZES, action="append")
    parser.add_argument("--renderer", choices=RENDERERS, action="append")
    parser.add_argument("--stream-rows", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    binaries = args.binary or [BIN / "wm"]

    if len(binaries) != len(args.output):
        parser.error("provide one output path per binary")

    if args.samples < 1 or args.repeats < 1:
        parser.error("samples and repeats must be positive")

    sizes = [size for size in SIZES if not args.size or size in args.size]
    renderers = [
        renderer for renderer in RENDERERS if not args.renderer or renderer in args.renderer
    ]
    machine = dict(
        host=hostname_hash(), kernel=platform.release(), cpus=sorted(os.sched_getaffinity(0))
    )
    reports = [
        dict(
            schema=1,
            repeats=args.repeats,
            samples=args.samples,
            renderers=renderers,
            machine=machine,
            binary_bytes=binary.stat().st_size,
            rows=[],
        )
        for binary in binaries
    ]

    for run in range(1, args.repeats + 1):
        for size in sizes:
            for renderer in renderers:
                order = range(len(binaries)) if run % 2 else reversed(range(len(binaries)))

                for index in order:
                    with scenario_deadline(20 + 2 * args.samples // REFRESH, label=renderer):
                        rows, resources = record(binaries[index], size, renderer, args.samples)

                    result = summarize(rows, resources, size, renderer, run, args.samples)
                    reports[index]["rows"].extend(result)

                    if args.stream_rows:
                        for row in result:
                            print(json.dumps(row, allow_nan=False), flush=True)

                    print(
                        index,
                        size,
                        renderer,
                        run,
                        [(row["latency_ns"]["p99"], row.get("missed")) for row in result],
                        file=sys.stderr if args.stream_rows else sys.stdout,
                        flush=True,
                    )

        for report, output in zip(reports, args.output):
            output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
