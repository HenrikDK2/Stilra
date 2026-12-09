"""A/B comparison of repeated captures with run-to-run noise.

`ab(baselines, candidates)` takes lists of capture directories (the repeats of each side) and
compares each metric as mean ± 95% CI (Welch t-test). A delta is `significant` only when the
Welch statistic exceeds its two-sided 5% critical value *and* the change is at least
`min_percent`, so noise inside a side never reads as a regression. With a single run on a side
the noise is unknown and the row says so instead of flagging.
"""

import json
import math
from statistics import fmean, stdev

SCHEMA_VERSION = 1

# Two-sided 5% Student t critical values for 1..30 degrees of freedom, then the normal limit.
T_CRITICAL = (
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228,
    2.201, 2.179, 2.160, 2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086,
    2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
)  # fmt: skip

# Lower is better for these; the rest are reported as `changed`.
LOWER_IS_BETTER = ("frame_p99_ns", "miss_percent", "wakes_per_s", "wakes_without_commit_percent")


def critical(df):
    return T_CRITICAL[min(max(int(df), 1), 30) - 1] if df < 30 else 1.96


def metrics(report):
    """Scalar metrics of one `report.json`, keyed `name` or `name:output`."""
    found = {}

    for output, row in (report.get("comparison_outputs") or {}).items():
        timing = row.get("timing") or {}

        if timing.get("p99") and row.get("frames"):
            found[f"frame_p99_ns:{output}"] = timing["p99"]
            found[f"miss_percent:{output}"] = 100 * row.get("misses", 0) / row["frames"]

    if rate := report.get("commit_rate"):
        found["commits_per_s"] = rate["commits_per_s"]
        found["wakes_per_s"] = rate["wakes_per_s"]
        found["wakes_without_commit_percent"] = 100 * rate["wakes_without_commit"] / rate["wakes"]

    return found


def side(runs):
    """`runs` are per-run metric dicts; returns metric -> values over the runs that have it."""
    names = set().union(*runs) if runs else set()

    return {name: [run[name] for run in runs if name in run] for name in sorted(names)}


def interval(values):
    mean = fmean(values)

    if len(values) < 2:
        return {"n": len(values), "mean": mean, "stdev": None, "ci95": None}

    deviation = stdev(values)
    half = critical(len(values) - 1) * deviation / math.sqrt(len(values))

    return {"n": len(values), "mean": mean, "stdev": deviation, "ci95": half}


def welch(old, new):
    """Welch t statistic and degrees of freedom, or None when a side has no spread."""
    if len(old) < 2 or len(new) < 2:
        return None

    va, vb = stdev(old) ** 2 / len(old), stdev(new) ** 2 / len(new)

    if va + vb == 0:
        return None

    t = (fmean(new) - fmean(old)) / math.sqrt(va + vb)
    df = (va + vb) ** 2 / (va**2 / (len(old) - 1) + vb**2 / (len(new) - 1))

    return t, df


def row(name, old, new, min_percent):
    before, after = interval(old), interval(new)
    percent = 100 * (after["mean"] - before["mean"]) / before["mean"] if before["mean"] else None
    test = welch(old, new)
    kind = name.split(":")[0]
    result = {
        "metric": name,
        "baseline": before,
        "candidate": after,
        "delta_percent": percent,
        "significant": None,
        "verdict": "noise unknown (need ≥2 runs per side)",
    }

    if test is None and min(len(old), len(new)) >= 2:
        # Identical repeats: any difference is real, none is noise.
        changed = after["mean"] != before["mean"]
        result["significant"] = changed and abs(percent or 0) >= min_percent
    elif test is not None:
        t, df = test
        result["t"] = t
        result["significant"] = abs(t) > critical(df) and abs(percent or 0) >= min_percent

    if result["significant"] is not None:
        if not result["significant"]:
            result["verdict"] = "within noise"
        elif kind in LOWER_IS_BETTER:
            result["verdict"] = "regression" if percent > 0 else "improvement"
        else:
            result["verdict"] = "changed"

    return result


def ab(baselines, candidates, min_percent=2.0):
    """Compare capture directories; each side is the list of its repeats."""
    try:
        runs = [
            [metrics(json.loads((path / "report.json").read_text())) for path in paths]
            for paths in (baselines, candidates)
        ]
    except (OSError, ValueError, KeyError, TypeError) as error:
        return {"schema_version": SCHEMA_VERSION, "status": "invalid", "reasons": [str(error)]}

    return compare_runs(*runs, min_percent)


def compare_runs(baseline_runs, candidate_runs, min_percent=2.0):
    old, new = side(baseline_runs), side(candidate_runs)
    shared = sorted(old.keys() & new.keys())

    if not shared:
        return {
            "schema_version": SCHEMA_VERSION,
            "status": "invalid",
            "reasons": ["no metric present on both sides"],
        }

    rows = [row(name, old[name], new[name], min_percent) for name in shared]
    regressed = any(r["verdict"] == "regression" for r in rows)

    return {
        "schema_version": SCHEMA_VERSION,
        "status": "regression" if regressed else "pass",
        "runs": {"baseline": len(baseline_runs), "candidate": len(candidate_runs)},
        "min_percent": min_percent,
        "rows": rows,
        "reasons": [],
    }


def markdown(result):
    lines = [
        "| Metric | Baseline (mean ± 95% CI) | Candidate | Δ% | Verdict |",
        "| --- | --- | --- | ---: | --- |",
    ]

    def cell(value):
        if value["ci95"] is None:
            return f"{value['mean']:.4g} (n={value['n']})"

        return f"{value['mean']:.4g} ± {value['ci95']:.2g} (n={value['n']})"

    for r in result.get("rows", ()):
        delta = "—" if r["delta_percent"] is None else f"{r['delta_percent']:+.1f}"
        lines.append(
            f"| {r['metric']} | {cell(r['baseline'])} | {cell(r['candidate'])} | {delta} | "
            f"{r['verdict']} |"
        )

    return "\n".join(lines)
