"""Compare saved Stage 2 benchmark runs."""

import argparse
from collections import defaultdict
from contextlib import nullcontext
import json
import math
from pathlib import Path
from statistics import median
import sys
import tempfile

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
}
# Metrics summed by the round stop rule. Binary size is reported but never
# counted (owner decision): disk size does not decide whether an area is done.
PRIMARY = {
    "p99": "latency",
    "cpu_ns": "CPU",
    "pss_kib": "RAM",
    "gpu_ns": "GPU",
    "wakeups": "wakeups",
}
RESOURCE_METRICS = ("cpu_ns", "rss_kib", "pss_kib", "wakeups", "gpu_ns")


def load(path):
    report = json.loads(path.read_text())

    if report["schema"] != 1 or report["repeats"] < 3 or report["samples"] < 1000:
        raise ValueError(f"{path}: need a full Stage 2 run")

    expected = set(range(1, report["repeats"] + 1))
    rows = defaultdict(dict)

    for row in report["rows"]:
        key = tuple(row[name] for name in ROW_FIELDS)
        run = row["run"]
        latency = row["latency_ns"]

        if run in rows[key] or (latency is None) != (key[0] == "Idle"):
            raise ValueError(f"{path}: invalid repeat {run} for {key}")

        if latency and latency["n"] != report["samples"]:
            raise ValueError(f"{path}: wrong sample count for {key}")

        metrics = {name: row[name] for name in RESOURCE_METRICS}
        metrics.update({name: latency[name] for name in LATENCY} if latency else {})
        rows[key][run] = metrics

    if not rows or any(runs.keys() != expected for runs in rows.values()):
        raise ValueError(f"{path}: incomplete repeats")

    rows[("wm executable",)] = {1: {"binary_bytes": report["binary_bytes"]}}

    return report, rows


def comparison(before, after, selectors):
    old, old_rows = load(before)
    new, new_rows = load(after)

    for field in ("machine", "samples", "renderers"):
        if old[field] != new[field]:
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


def round_report(metrics):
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
    elif gains and total < 10:
        print("area optimized")

    return 0


def measure_pair(before, after, out, software_only):
    sys.dont_write_bytecode = True
    from bench_stage2 import paired_reports

    renderers = ["software"] if software_only else ["software", "vulkan"]
    reports = paired_reports(out, (before, after), renderers)
    paths = (out / "before.json", out / "after.json")

    for path, report in zip(paths, reports):
        path.write_text(json.dumps(report, allow_nan=False))

    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)

    for mode in ("gate", "round"):
        command = modes.add_parser(
            mode,
            prog=f"just bench-{mode}",
            formatter_class=argparse.RawDescriptionHelpFormatter,
            epilog=f'Examples: just bench-{mode} before.json after.json --row "exact row label"',
        )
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

    args = parser.parse_args()

    if args.software_only and not args.release_dirs:
        parser.error("--software-only requires --release-dirs")

    try:
        with tempfile.TemporaryDirectory() if args.release_dirs else nullcontext() as directory:
            paths = (args.before, args.after)

            if directory is not None:
                paths = measure_pair(*paths, Path(directory), args.software_only)

            metrics = list(comparison(*paths, args.row))

        return (gate if args.mode == "gate" else round_report)(metrics)
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"bench {args.mode}: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
