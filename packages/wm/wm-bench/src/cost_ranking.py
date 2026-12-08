"""Generate the desktop cost ranking from bench JSON and the usage profile."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median
from typing import NamedTuple

FRAME_NS = 1e9 / 120
STALL_NS = 50_000_000
RUNS_PER_ROW = {1, 2, 3}
# Effects mode of the rows that carry fixed effects settings.
FIXED_EFFECTS_MODE = "75%/24/20%"
STOCK_DRAG = "Output-sized stock drag"
# Loaded baseline in cde3900, 1000 motions at 5120x1440.
STOCK_DRAG_BASELINE_P99_NS = 16_722_576
FRAME_ROWS = {
    "Client commit/frame",
    "Workspace switch",
    "Window map",
    "Window unmap",
    "Focus change",
    "Layout change",
    "Float drag",
    "Float resize",
    "Effects redraw",
    "Effects wallpaper fade",
    STOCK_DRAG,
    "Float drag over tile",
    "Float resize at visible edge",
    "Wallpaper transition frame",
}
HDR_ROWS = {"Client commit/frame", "Client commit/frame (PQ)", "CPU under 120 Hz client"}
SCALED_ROWS = {"Client commit/frame (scale 1.5)", "Client commit/host frame (nested scale 1.5)"}
USAGE_ALIASES = {
    **dict.fromkeys(SCALED_ROWS, "Client commit/frame"),
    "Layout change (new content)": "Layout change",
    "Client commit/frame (PQ)": "Client commit/frame",
}
SIZES = ("1920x1080", "5120x1440")
EFFECT_ROWS = {"Effects redraw", "Effects wallpaper fade"}
CONTINUOUS = {"Idle wakeups", "PSS", "CPU under 120 Hz client"}
CPU_OPERATION = "CPU under 120 Hz client"
WAKEUP_OPERATION = "Idle wakeups"
PSS_OPERATION = "PSS"
LAYOUT_NEW_CONTENT = "Layout change (new content)"
# Sort groups: budget or stall overrides lead, then timed costs, then units of their own.
PRIORITY_OVERRIDE = 0
PRIORITY_TIMED = 1
PRIORITY_WAKEUPS = 2
PRIORITY_MEMORY = 3
NS_TO_MS = 1e-6
SECONDS_PER_HOUR = 3600
KIB_PER_MIB = 1024
NO_VALUE = "—"
TABLE_HEADER = (
    "| Operation · output · effects · HDR | Cost p50 | p95 | p99 | Frequency/h "
    "| Weighted impact | Override flag | Owner module | p99 spread | Cold max (ms) "
    "| Best competitor | Beats best? |"
)
TABLE_RULE = "| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | ---: | --- | --- |"


class UsageEntry(NamedTuple):
    """Usage profile row: how often an operation happens and which module owns it."""

    rate_per_hour: float
    owner: str


class RunKey(NamedTuple):
    """One matrix cell: operation, output size, effects mode and HDR state."""

    operation: str
    size: str
    effects: str
    hdr: str


class CostUnit(NamedTuple):
    """Display unit and weighting of an operation's cost."""

    priority: int
    factor: float
    unit: str
    weight: float
    impact_unit: str


class RankedRow(NamedTuple):
    """Table row; sorts by priority, then by descending weighted impact."""

    priority: int
    negative_weight: float
    cells: list


def profile(path):
    """Parse the usage profile table into operation -> UsageEntry."""
    result = {}

    for line in path.read_text().splitlines():
        if not line.startswith("|"):
            continue

        operation, rate, _, owner = [cell.strip() for cell in line.strip("|").split("|")]

        if operation not in ("Operation", "---"):
            result[operation] = UsageEntry(float(rate), owner)

    return result


def competitor_metrics(row):
    """Metrics one competitor run reports, keyed by operation name."""
    metrics = {PSS_OPERATION: row["mapped"] / 1024}

    if row.get("mapped_wake") is not None:
        metrics[WAKEUP_OPERATION] = row["mapped_wake"]

    if row["key"]:
        metrics["Key press"] = row["key"][0]

    # Sway requests the same 120 Hz output mode as the desktop CPU workload.
    if row["case"].startswith("sway-"):
        metrics[CPU_OPERATION] = row["cpu"]

    return metrics


def competitors(path):
    """Best competitor median per (operation, size) as (median, case)."""
    samples = defaultdict(list)

    for row in json.loads(path.read_text())["runs"]:
        if row["case"] == "wm" or "error" in row:
            continue

        for operation, value in competitor_metrics(row).items():
            samples[operation, row["size"], row["case"]].append(value)

    best = {}

    for (operation, size, case), values in samples.items():
        candidate = median(values), case
        key = (operation, size)

        if key not in best or candidate < best[key]:
            best[key] = candidate

    return best


def group_runs(desktop_rows):
    """Group desktop rows by matrix cell, then by run number."""
    groups = defaultdict(dict)

    for row in desktop_rows:
        key = RunKey(row["operation"], row["size"], row["effects"], row.get("hdr", "off"))
        runs = groups[key]

        if row["run"] in runs or row["n"] < 1:
            raise ValueError(f"duplicate or empty run: {row}")

        runs[row["run"]] = row

    return groups


def expected_matrix(data, usage, groups):
    """Every matrix cell a complete report must contain."""
    standard = usage.keys() - EFFECT_ROWS - {STOCK_DRAG}
    expected = {
        RunKey(operation, size, mode, "off")
        for operation in standard
        for size in SIZES
        for mode in ("on", "off")
    }
    expected.update(
        RunKey(operation, size, FIXED_EFFECTS_MODE, "off")
        for operation in EFFECT_ROWS
        for size in SIZES
    )

    if "content" in data:
        expected.update(
            RunKey(LAYOUT_NEW_CONTENT, size, mode, "off")
            for size in SIZES
            for mode in ("on", "off")
        )

    if data.get("desktop_scaled") or any(key.operation in SCALED_ROWS for key in groups):
        expected.update(
            RunKey(operation, size, mode, "off")
            for operation in SCALED_ROWS
            for size in SIZES
            for mode in ("on", "off")
        )

    expected.add(RunKey(STOCK_DRAG, "5120x1440", "off", "off"))

    # Historical reports predate the optional HDR matrix.
    if data.get("desktop_hdr") or any(key.hdr == "on" for key in groups):
        expected.update(
            RunKey(operation, size, "off", "on") for operation in HDR_ROWS for size in SIZES
        )

    return expected


def override_flags(operation, base_operation, p99):
    """Frame-budget and stall flags for one row."""
    flags = []

    if base_operation in FRAME_ROWS and p99 > FRAME_NS:
        flags.append("120 Hz miss")
    elif operation == STOCK_DRAG and STOCK_DRAG_BASELINE_P99_NS > FRAME_NS:
        flags.append("120 Hz miss (loaded baseline)")

    if operation not in CONTINUOUS and p99 > STALL_NS:
        flags.append("stall")

    return flags


def cost_unit(operation, p50, rate, has_flags):
    """Pick the display unit, sort priority and weighted impact of an operation."""
    priority = PRIORITY_OVERRIDE if has_flags else PRIORITY_TIMED
    factor, unit = NS_TO_MS, "ms"
    weight, impact_unit = p50 * rate / 1e9, "s/h"

    if operation == CPU_OPERATION:
        unit = "ms CPU/s"
    elif operation == WAKEUP_OPERATION:
        priority, factor, unit = PRIORITY_WAKEUPS, 1, "switch/s"
        weight, impact_unit = p50 * rate, "switch/h"
    elif operation == PSS_OPERATION:
        priority, factor, unit = PRIORITY_MEMORY, 1 / KIB_PER_MIB, "MiB"
        weight, impact_unit = p50 * factor * rate / SECONDS_PER_HOUR, "MiB·h/h"

    return CostUnit(priority, factor, unit, weight, impact_unit)


def competitor_cells(data, best, key, p50, unit):
    """Best-competitor and beats-best cells; only plain rows compare."""
    comparison = None

    if (key.effects, key.hdr) == ("off", "off") and not data.get("content"):
        comparison = best.get((key.operation, key.size))

    if not comparison:
        return ["n/a", "n/a"]

    value, case = comparison
    beats = "n/a"

    if "content" in data:
        beats = "yes" if p50 * unit.factor < value else "no"

    return [f"{case} {value:.4f} {unit.unit}", beats]


def ranked_row(data, best, usage, key, runs, suffix):
    """Build the table row of one matrix cell from its three runs."""
    operation, size, mode, hdr = key

    if runs.keys() != RUNS_PER_ROW:
        raise ValueError(f"incomplete runs: {operation}, {size}, {mode}, HDR {hdr}")

    base_operation = USAGE_ALIASES.get(operation, operation)
    rate, owner = usage[base_operation]
    p50, p95, p99 = (
        median(run[percentile] for run in runs.values()) for percentile in ("p50", "p95", "p99")
    )
    tails = [run["p99"] for run in runs.values()]
    flags = override_flags(operation, base_operation, p99)
    unit = cost_unit(operation, p50, rate, bool(flags))

    if operation in CONTINUOUS:
        flags.append("continuous")

    values = [f"{x * unit.factor:.4f}" for x in (p50, p95, p99, max(tails) - min(tails))]
    cold = NO_VALUE

    if operation in EFFECT_ROWS:
        cold = f"{max(run['cold_max'] for run in runs.values()) * unit.factor:.4f}"

    color = " · HDR on" if hdr == "on" else ""
    cells = [
        f"{operation} · {size} · {mode}{color}{suffix}",
        f"{values[0]} {unit.unit}",
        values[1],
        values[2],
        f"{rate:g}",
        f"{unit.weight:.5f} {unit.impact_unit}",
        ", ".join(flags) or NO_VALUE,
        owner,
        values[3],
        cold,
    ]
    cells.extend(competitor_cells(data, best, key, p50, unit))

    return RankedRow(unit.priority, -unit.weight, cells)


def report_header(label, source, competitor_path):
    """Title, method notes and table header lines."""
    if competitor_path:
        competitor_note = (
            f"Competitor source [{competitor_path.name}]({competitor_path.name}). "
            "Compare median key p50, static-client PSS and wakeups, "
            "and active CPU at a requested 120 Hz. "
            "Historical synthetic desktop runs lack a beats-best flag."
        )
    else:
        competitor_note = "No competitor data."

    return [
        "# Desktop cost ranking",
        "",
        label,
        "",
        f"Source [{source}]({source}). Three independent runs per row. "
        "Costs are medians of run percentiles. "
        "Spread is maximum minus minimum run p99, in the cost unit. "
        "Cold max is the worst of the first five qualifying frames "
        "across the three fixed-effects runs.",
        "",
        "Frame-budget and stall overrides lead. "
        "Within each group, sort by p50 × frequency. "
        "Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. "
        "Configurations are alternatives. Latency spans overlap.",
        "",
        "The stock drag keeps its loaded-baseline override (p99 "
        f"{STOCK_DRAG_BASELINE_P99_NS / 1e6:.3f} ms, cde3900) when fresh runs meet the budget. "
        "The row's costs come from the fresh runs.",
        "",
        competitor_note,
        "",
        TABLE_HEADER,
        TABLE_RULE,
    ]


def generate(data, usage, label, source, competitor_path=None):
    """Render the cost ranking markdown; raise when the run matrix is incomplete."""
    best = competitors(competitor_path) if competitor_path else {}
    groups = group_runs(data["desktop"])
    expected = expected_matrix(data, usage, groups)

    if groups.keys() != expected:
        raise ValueError(f"incomplete matrix: {groups.keys() ^ expected}")

    tags = sorted(v for v in data.get("content", {}).values() if v.startswith("synthetic-"))
    suffix = " · " + ", ".join(tags) if tags else ""
    rows = [ranked_row(data, best, usage, key, runs, suffix) for key, runs in groups.items()]
    table = ["| " + " | ".join(row.cells) + " |" for row in sorted(rows)]

    return "\n".join(report_header(label, source, competitor_path) + table) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json", type=Path)
    parser.add_argument("--profile", type=Path, default=Path("docs/performance/usage-profile.md"))
    parser.add_argument("--label", default="Desktop benchmark")
    parser.add_argument(
        "--output", type=Path, default=Path("docs/performance/benchmarks/cost-ranking.md")
    )
    parser.add_argument("--competitors", action="store_true", help="include saved peer comparisons")
    args = parser.parse_args()
    usage = profile(args.profile)
    directory = Path(__file__).resolve().parents[4] / "docs/performance/benchmarks"
    latest = (
        max(directory.glob("????-??-??-competitors.json"), default=None)
        if args.competitors
        else None
    )
    result = generate(json.loads(args.json.read_text()), usage, args.label, args.json.name, latest)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    staged = args.output.with_suffix(".tmp")
    staged.write_text(result)
    staged.replace(args.output)


if __name__ == "__main__":
    main()
