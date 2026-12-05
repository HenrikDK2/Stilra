"""Embedded benchmark CLI and native Wayland workloads."""

import argparse
import json
import os
from pathlib import Path
import re
import signal

import bench_session
from bench_drag import GRAB_SCENARIOS, drag_latency
from bench_xwayland import xwayland
from driver_latency import latency
from driver_resources import resources

MIN_OUTPUT_EDGE = 5
MAX_OUTPUT_EDGE = 8192
OUTPUT_SIZE_PATTERN = r"[1-9]\d*x[1-9]\d*"
PERCENTILE_COLUMNS = ("n", "min", "p50", "p95", "p99", "max")
# Environment variables that change the workload content; recorded in every result.
WORKLOAD_SETTINGS = (
    "WM_BENCH_CONTENT",
    "WM_BENCH_SEED",
    "WM_BENCH_DAMAGE",
    "WM_BENCH_WALLPAPER",
    "WM_BENCH_LAUNCH",
    "WM_BENCH_SHADOW",
)


def table(result):
    """Print the nearest-rank table for latency results, JSON for the rest."""
    if "metrics_ns" not in result:
        print(json.dumps(result, indent=2))
        return

    print("nearest-rank, nanoseconds")
    columns = "".join(f"{name:>12}" for name in PERCENTILE_COLUMNS)
    print(f"{'metric':<15}" + columns)

    for name, summary in result["metrics_ns"].items():
        print(f"{name:<15}" + "".join(f"{str(value):>12}" for value in summary.values()))

    print(
        "requested",
        result["requested"],
        "attempted",
        result["attempted"],
        "failures",
        result["failures"],
        "malformed trace lines",
        result["malformed_lines"],
    )


def build_parser():
    """Argument parser with latency, xwayland and resources subcommands."""
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="command", required=True)
    latency_parser = commands.add_parser("latency")
    latency_parser.add_argument(
        "--scenario", choices=("focus", "launch", *GRAB_SCENARIOS), required=True
    )
    latency_parser.add_argument("--iterations", type=int, required=True)
    latency_parser.add_argument("--load", action="store_true")
    latency_parser.add_argument(
        "--smoke", action="store_true", help="run a drag row without warmup"
    )
    xwayland_parser = commands.add_parser("xwayland")
    xwayland_parser.add_argument("--iterations", type=int, default=1000)
    xwayland_parser.add_argument("--maps", type=int, default=16)
    xwayland_parser.add_argument("--sessions", type=int, default=3)
    xwayland_parser.add_argument("--properties", type=int, default=5000)
    xwayland_parser.add_argument("--windows", type=int, default=8)

    for subparser in (commands.add_parser("resources"), latency_parser, xwayland_parser):
        subparser.add_argument("--output", type=Path)
        subparser.add_argument("--size", default=bench_session.SIZE)

    return parser


def output_size_is_valid(size):
    """True for WIDTHxHEIGHT with each edge in the supported range."""
    if not re.fullmatch(OUTPUT_SIZE_PATTERN, size):
        return False

    return all(MIN_OUTPUT_EDGE <= int(edge) <= MAX_OUTPUT_EDGE for edge in size.split("x"))


def run_command(args, parser):
    """Run the selected workload and return its result dictionary."""
    size = bench_session.SIZE

    if args.command == "latency":
        if args.iterations < 1:
            parser.error("iterations must be positive")

        if args.scenario in GRAB_SCENARIOS:
            return drag_latency(args.iterations, args.load, size, args.scenario, smoke=args.smoke)

        return latency(args.scenario, args.iterations, args.load)

    if args.command == "xwayland":
        counts = (args.iterations, args.maps, args.sessions, args.properties, args.windows)

        if min(counts) < 1:
            parser.error("Xwayland counts must be positive")

        return xwayland(*counts, size)

    return resources()


def main():
    parser = build_parser()
    args = parser.parse_args()
    bench_session.SIZE = args.size

    if not output_size_is_valid(args.size):
        parser.error("invalid output size")

    result = run_command(args, parser)
    result["content_overrides"] = {
        name: os.environ[name] for name in WORKLOAD_SETTINGS if name in os.environ
    }
    output = args.output or Path(args.command + ".json")
    output.write_text(json.dumps(result, indent=2) + "\n")
    table(result)

    if result.get("failures") or result.get("malformed_lines"):
        raise SystemExit(1)


def terminate(signum, frame):
    """Turn SIGTERM into a normal exit so session cleanup runs."""
    raise SystemExit(128 + signum)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, terminate)
    main()
