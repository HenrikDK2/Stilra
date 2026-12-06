"""Compare saved Stage 2 benchmark runs."""

import argparse
from collections import defaultdict
from contextlib import nullcontext
import json
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
import bench_paths  # noqa: F401
from bench_build import git_revision
from bench_churn import MAX_CYCLES
from bench_stage2_host import claim_stage2
from bench_suite import STARTUP_SAMPLES, area_arguments, scenario_names

ROW_FIELDS = ("operation", "size", "renderer", "effects")
LATENCY = ("p50", "p95", "p99", "max")
# Units are ns per workload, KiB at its end, switches per workload and bytes.
FLOORS = {
    **dict.fromkeys(LATENCY, 1_000),
    "cpu_ns": 100_000,
    "rss_kib": 64,
    "pss_kib": 64,
    "wakeups": 1,
    "gpu_ns": 100_000,
    "binary_bytes": 0,
    "missed": 1,
    "cpu_ns_per_frame": 1_000,
    "cpu_ns_per_event": 1_000,
}
# Metrics summed by the round stop rule. Binary size is reported but never
# counted (owner decision): disk size does not decide whether an area is done.
PRIMARY = {
    "p99": "latency",
    "cpu_ns": "CPU",
    "cpu_ns_per_frame": "CPU",
    "cpu_ns_per_event": "CPU",
    "pss_kib": "RAM",
    "gpu_ns": "GPU",
    "wakeups": "wakeups",
}
RESOURCE_METRICS = ("cpu_ns", "rss_kib", "pss_kib", "wakeups", "gpu_ns")
MINIMAL_RESOURCE_AREAS = {"idle", "files", "panel", "swipe", "churn", "energy", "energy-idle"}
SHARED_COMPONENT_WINDOW = {
    "Editor configure to commit",
    "Editor save to publish",
    "Power menu hide",
}


def row_area(operation, effects):
    """Identify rows in saved reports that predate explicit area metadata."""
    if "game" in operation.lower():
        return "game"

    if operation.startswith("Idle "):
        return "idle"

    if operation.startswith("Swipe "):
        return "swipe"

    if operation.startswith("DMA-BUF"):
        return "compose"

    if "resize" in operation.lower():
        return "resize"

    return {
        "Idle": "idle",
        "Key press": "input",
        "Pointer motion": "input",
        "Cold first frame": "startup",
        "Output share copy": "capture",
        "ICC commit/frame": "color",
        "ICC CPU/frame": "color",
        "HDR ICC commit/frame": "color",
        "HDR ICC CPU/frame": "color",
        "Night light commit/frame": "color",
        "Night light CPU/frame": "color",
        "Uncorrected commit/frame": "color",
        "Uncorrected CPU/frame": "color",
    }.get(operation, "effects" if effects == "on" else "compose")


def load(path):
    report = json.loads(path.read_text())

    minimum = {1: 1000, 2: 8}.get(report["schema"])

    startup_pairs = (
        report["schema"] == 2
        and report["repeats"] >= 8
        and report["samples"] >= 1
        and all(row.get("area") == "startup" for row in report["rows"])
    )

    if not startup_pairs and (
        minimum is None or report["repeats"] < 3 or report["samples"] < minimum
    ):
        raise ValueError(f"{path}: need a full Stage 2 run")

    expected = set(range(1, report["repeats"] + 1))
    rows = defaultdict(dict)
    areas = {}

    for row in report["rows"]:
        key = tuple(row[name] for name in ROW_FIELDS)
        run = row["run"]
        latency = row["latency_ns"]
        idle = key[0] in ("Idle", "Xwayland idle") or key[0].startswith("Idle ")

        if run in rows[key] or (latency is None) != (idle or row.get("area") == "energy"):
            raise ValueError(f"{path}: invalid repeat {run} for {key}")

        operation, _, renderer, effects = key
        areas[key] = row.get("area", row_area(operation, effects))
        count = report["samples"]

        if operation == "Cold first frame":
            count = STARTUP_SAMPLES
        elif operation.startswith("Files thumbnail decode ("):
            from bench_files_thumbnails import COUNT

            count = COUNT
        elif operation.endswith(("CPU/frame", "CPU/event")) or operation == (
            "Xwayland cold connect/frame"
        ):
            count = 1
        elif areas[key] == "churn":
            count = min(count, MAX_CYCLES)

        if latency and latency["n"] != count:
            raise ValueError(f"{path}: wrong sample count for {key}")

        metrics = {name: latency[name] for name in LATENCY} if latency else {}

        if areas[key] != "startup":
            metrics.update({name: row[name] for name in RESOURCE_METRICS})

        if areas[key] == "components" and renderer == "client":
            # Standalone kernel subprocesses have no compositor or GPU window.
            metrics = {name: metrics[name] for name in (*LATENCY, "cpu_ns")}
        elif operation.endswith("CPU/frame"):
            metrics = {"cpu_ns_per_frame": latency["p50"]}
        elif operation.endswith("CPU/event"):
            for name in LATENCY:
                del metrics[name]

            metrics["cpu_ns_per_event"] = latency["p50"]
        elif operation in SHARED_COMPONENT_WINDOW:
            metrics = {name: latency[name] for name in LATENCY}
        elif areas[key] == "xwayland":
            # The CPU/event row owns the mixed run's shared resource window.
            if operation not in ("Xwayland idle", "Xwayland Vulkan XCB frame interval"):
                metrics = {name: latency[name] for name in LATENCY}
        elif areas[key] == "multimonitor":
            if operation != "WM-1 cadence with WM-2 idle":
                for metric in RESOURCE_METRICS:
                    metrics.pop(metric)
        elif (
            report["schema"] == 2
            and not report.get("expanded")
            and operation != "Idle"
            and areas[key] not in MINIMAL_RESOURCE_AREAS
            and areas[key] != "startup"
        ):
            for metric in ("cpu_ns", "rss_kib", "pss_kib", "wakeups"):
                metrics.pop(metric)

        if "cpu_ns_per_frame" in row:
            metrics["cpu_ns_per_frame"] = row["cpu_ns_per_frame"]
            metrics.pop("cpu_ns")

        if "missed" in row:
            metrics["missed"] = row["missed"]

        rows[key][run] = metrics

    if not rows or any(runs.keys() != expected for runs in rows.values()):
        raise ValueError(f"{path}: incomplete repeats")

    rows[("wm executable",)] = {1: {"binary_bytes": report["binary_bytes"]}}

    return report, rows, areas


def comparison(before, after, selectors, area=None):
    old, old_rows, old_areas = load(before)
    new, new_rows, new_areas = load(after)

    if area:
        old_rows = {key: runs for key, runs in old_rows.items() if old_areas.get(key) == area}
        new_rows = {key: runs for key, runs in new_rows.items() if new_areas.get(key) == area}

        if not old_rows or not new_rows:
            raise ValueError(f"no rows for area {area}")

    for field in ("schema", "machine", "samples", "repeats", "expanded"):
        if old.get(field) != new.get(field):
            raise ValueError(f"runs differ in {field}")

    if not selectors and old_rows.keys() != new_rows.keys():
        raise ValueError("runs have different workload rows")

    labels = {" / ".join(key): key for key in old_rows.keys() & new_rows.keys()}
    unknown = set(selectors).difference(labels)

    if unknown:
        raise ValueError(f"unknown rows: {', '.join(sorted(unknown))}")

    for label in sorted(set(selectors) if selectors else labels):
        key = labels[label]
        old_runs = old_rows[key].values()
        new_runs = new_rows[key].values()
        screenshot = key[0] in ("Local screenshot to file", "Portal screenshot to file")
        optional_resources = screenshot or old_areas.get(key) in ("files", "panel", "swipe")

        for metric in next(iter(old_runs)):
            left = [run[metric] for run in old_runs]
            right = [run[metric] for run in new_runs]
            values = left + right

            if any(
                value is not None and (not math.isfinite(value) or value < 0) for value in values
            ):
                raise ValueError(f"{label}: invalid {metric}")

            if not any(value is None for value in values):
                yield label, metric, left, right
            elif (metric == "pss_kib" or optional_resources) and all(
                value is None for value in values
            ):
                continue
            elif metric != "gpu_ns" or any(value is not None for value in left):
                raise ValueError(f"{label}: incomplete {metric} coverage")


def mad(samples, center):
    return median(abs(sample - center) for sample in samples)


def gate(metrics):
    regressions = defaultdict(list)

    for label, metric, left, right in metrics:
        before, after = median(left), median(right)
        relative = 0 if metric == "binary_bytes" else before * 0.05
        threshold = max(FLOORS[metric], relative, 3 * max(mad(left, before), mad(right, after)))

        if after - before > threshold:
            regressions[label].append(f"{metric} {before} -> {after} (limit +{threshold:g})")

    for label, changes in regressions.items():
        print(f"{label}: {', '.join(changes)}")

    return int(bool(regressions))


def round_report(metrics, *, startup=False):
    gains = defaultdict(list)
    undefined = False

    for label, metric, left, right in metrics:
        before, after = median(left), median(right)
        category = PRIMARY.get(metric)

        if before == 0 and after > 0:
            print(f"{label}: {metric} 0 -> {after} (percent undefined)")
            undefined |= category is not None
            continue

        change = 100 * (after - before) / before if before else 0
        print(f"{label}: {metric} {before} -> {after} ({change:+.2f}%)")

        if category:
            gains[category].append(-change)

    total = sum(sum(values) / len(values) for values in gains.values())
    print(f"Summed gain: {total:+.2f}% across {', '.join(gains)}")

    if undefined:
        print("Stop rule unavailable: a primary metric increased from zero")
    elif gains and total < 5:
        print("advance to next ranked startup component" if startup else "area optimized")

    return 0


def measure_pair(before, after, out, software_only, *, full=False, area=None, **options):
    from bench_stage2 import paired_reports

    renderers = ["software"] if software_only else ["software", "vulkan"]
    reports = paired_reports(out, (before, after), renderers, full=full, area=area, **options)
    paths = (out / "before.json", out / "after.json")

    for path, report in zip(paths, reports):
        path.write_text(json.dumps(report, allow_nan=False))

    return paths


def main(*, sandbox=False):
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)

    for mode in ("gate", "round"):
        command = modes.add_parser(
            mode,
            prog=f"just bench-{mode}",
            formatter_class=argparse.RawDescriptionHelpFormatter,
            epilog=f'Examples: just bench-{mode} before.json after.json --row "exact row label"',
        )
        area_arguments(command)
        command.add_argument("before", type=Path)
        command.add_argument("after", type=Path)
        command.add_argument(
            "--release-dirs", action="store_true", help="measure two prepared releases in pairs"
        )
        command.add_argument(
            "--software-only", action="store_true", help="restrict paired measurement to software"
        )
        command.add_argument(
            "--row", action="append", default=[], help="exact row label, repeatable"
        )
        command.add_argument("--only", action="append", help="repeatable startup scenario filter")

    args = parser.parse_args()

    if (args.software_only or args.full) and not args.release_dirs:
        parser.error("--software-only and --full require --release-dirs")

    if args.only and (
        not args.release_dirs
        or args.area != "startup"
        or set(args.only).difference(scenario_names(args.area))
    ):
        parser.error("--only requires --release-dirs, --area startup and valid startup scenarios")

    if sandbox and args.release_dirs:
        claim_stage2()
        return subprocess.call(
            ["scripts/dev/sandbox", sys.executable, __file__, *sys.argv[1:]],
            env=os.environ | {"WM_BENCH_REVISION": git_revision()},
        )

    try:
        with tempfile.TemporaryDirectory() if args.release_dirs else nullcontext() as directory:
            paths = (args.before, args.after)

            if directory is not None:
                paths = measure_pair(
                    *paths,
                    Path(directory),
                    args.software_only,
                    full=args.full,
                    area=args.area,
                    only=args.only,
                )

            metrics = list(comparison(*paths, args.row, args.area))

        if args.mode == "gate":
            return gate(metrics)

        return round_report(metrics, startup=args.area == "startup")
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"bench {args.mode}: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sandbox = sys.argv[1:2] == ["--sandbox"]

    if sandbox:
        del sys.argv[1]

    sys.exit(main(sandbox=sandbox))
