"""Generate the desktop cost ranking from bench JSON and the usage profile."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median

FRAME_NS = 1e9 / 120
STALL_NS = 50_000_000
STOCK_DRAG = "Output-sized stock drag"
# Loaded baseline in cde3900, 1000 motions at 5120x1440.
STOCK_DRAG_BASELINE_P99_NS = 16_722_576
FRAME_ROWS = {"Client commit/frame", "Workspace switch", "Window map", "Window unmap",
              "Focus change", "Layout change", "Float drag", "Float resize",
              "Effects redraw", "Effects wallpaper fade", STOCK_DRAG, "Float drag over tile", "Float resize at visible edge", "Wallpaper transition frame"}
HDR_ROWS = {"Client commit/frame", "Client commit/frame (PQ)", "CPU under 120 Hz client"}
USAGE_ALIASES = {"Client commit/frame (PQ)": "Client commit/frame"}
SIZES = ("1920x1080", "5120x1440")
EFFECT_ROWS = {"Effects redraw", "Effects wallpaper fade"}
CONTINUOUS = {"Idle wakeups", "PSS", "CPU under 120 Hz client"}


def profile(path):
    result = {}
    for line in path.read_text().splitlines():
        if line.startswith("|"):
            operation, rate, _, owner = [s.strip() for s in line.strip("|").split("|")]
            if operation not in ("Operation", "---"):
                result[operation] = float(rate), owner
    return result


def generate(data, usage, label, source):
    groups = defaultdict(dict)
    for row in data["desktop"]:
        runs = groups[row["operation"], row["size"], row["effects"], row.get("hdr", "off")]
        if row["run"] in runs or row["n"] < 1:
            raise ValueError(f"duplicate or empty run: {row}")
        runs[row["run"]] = row
    standard = usage.keys() - EFFECT_ROWS - {STOCK_DRAG}
    expected = {(op, size, mode, "off") for op in standard for size in SIZES
                for mode in ("on", "off")}
    expected.update((op, size, "75%/24/20%", "off") for op in EFFECT_ROWS for size in SIZES)
    expected.add((STOCK_DRAG, "5120x1440", "off", "off"))
    # Historical reports predate the optional HDR matrix.
    if data.get("desktop_hdr") or any(hdr == "on" for _, _, _, hdr in groups):
        expected.update((op, size, "off", "on") for op in HDR_ROWS for size in SIZES)
    if groups.keys() != expected:
        raise ValueError(f"incomplete matrix: {groups.keys() ^ expected}")
    rows = []
    for (op, size, mode, hdr), runs in groups.items():
        if runs.keys() != {1, 2, 3}:
            raise ValueError(f"incomplete runs: {op}, {size}, {mode}, HDR {hdr}")
        base_op = USAGE_ALIASES.get(op, op)
        freq, owner = usage[base_op]
        p50, p95, p99 = (median(r[key] for r in runs.values()) for key in ("p50", "p95", "p99"))
        tails = [r["p99"] for r in runs.values()]
        flags = []
        if base_op in FRAME_ROWS and p99 > FRAME_NS:
            flags.append("120 Hz miss")
        elif op == STOCK_DRAG and STOCK_DRAG_BASELINE_P99_NS > FRAME_NS:
            flags.append("120 Hz miss (loaded baseline)")
        if op not in CONTINUOUS and p99 > STALL_NS:
            flags.append("stall")
        priority = 0 if flags else 1
        factor, unit = 1e-6, "ms"
        weight, impact_unit = p50 * freq / 1e9, "s/h"
        if op in CONTINUOUS:
            flags.append("continuous")
        if op == "CPU under 120 Hz client":
            unit = "ms CPU/s"
        elif op == "Idle wakeups":
            priority, factor, unit = 2, 1, "switch/s"
            weight, impact_unit = p50 * freq, "switch/h"
        elif op == "PSS":
            priority, factor, unit = 3, 1/1024, "MiB"
            weight, impact_unit = p50 * factor * freq / 3600, "MiB·h/h"
        values = [f"{x*factor:.4f}" for x in (p50, p95, p99, max(tails)-min(tails))]
        cold = f"{max(r['cold_max'] for r in runs.values()) * factor:.4f}" if op in EFFECT_ROWS else "—"
        color = " · HDR on" if hdr == "on" else ""
        cells = [f"{op} · {size} · {mode}{color}", f"{values[0]} {unit}", values[1], values[2],
                 f"{freq:g}", f"{weight:.5f} {impact_unit}", ", ".join(flags) or "—", owner, values[3], cold]
        rows.append((priority, -weight, cells))
    lines = ["# Desktop cost ranking", "", label, "",
             f"Source [{source}]({source}). Three independent runs per row. "
             "Costs are medians of run percentiles. Spread is maximum minus minimum run p99, in the cost unit. "
             "Cold max is the worst of the first five qualifying frames across the three fixed-effects runs.",
             "", "Frame-budget and stall overrides lead. Within each group, sort by p50 × frequency. "
             "Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. "
             "Configurations are alternatives. Latency spans overlap.", "",
             f"The stock drag keeps its loaded-baseline override (p99 "
             f"{STOCK_DRAG_BASELINE_P99_NS / 1e6:.3f} ms, cde3900) when fresh runs meet the budget. "
             "The row's costs come from the fresh runs.", "",
             "| Operation · output · effects · HDR | Cost p50 | p95 | p99 | Frequency/h | Weighted impact | Override flag | Owner module | p99 spread | Cold max (ms) |",
             "| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | ---: |"]
    return "\n".join(lines + ["| " + " | ".join(cells) + " |" for _, _, cells in sorted(rows)]) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json", type=Path)
    parser.add_argument("--profile", type=Path, default=Path("docs/benchmarks/usage-profile.md"))
    parser.add_argument("--label", default="Desktop benchmark")
    parser.add_argument("--output", type=Path, default=Path("docs/benchmarks/cost-ranking.md"))
    args = parser.parse_args()
    usage = profile(args.profile)
    result = generate(json.loads(args.json.read_text()), usage, args.label, args.json.name)
    tmp = args.output.with_suffix(".tmp")
    tmp.write_text(result)
    tmp.replace(args.output)
