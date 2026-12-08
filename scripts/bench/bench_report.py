"""Assemble and publish the desktop benchmark report."""

import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import socket
import subprocess as sp
import sys
import tempfile

from bench_build import command
from bench_latency import BenchRunner, LatencyRun, drag_runs, idle_and_load_runs
import bench_markdown as markdown

DESKTOP_TOOLS = Path("packages/wm/wm-bench/src")
BENCHMARK_DIRECTORY = Path("docs/performance/benchmarks")
DEFAULT_SIZE = "1920x1080"
SIBLING_SCRIPTS = Path(__file__).parent


def run_desktop_report(exe, out, quick):
    """Run the desktop operations report and return its JSON lines."""
    with (out / "desktop.jsonl").open("w+") as stream:
        report_args = [sys.executable, DESKTOP_TOOLS / "desktop_report.py", exe]

        if quick:
            report_args.append("--quick")

        sp.run(report_args, stdout=stream, check=True)
        stream.seek(0)
        return [json.loads(line) for line in stream]


def run_effects_report(snapshot):
    """Measure fixed effects rows with the sibling bench-effects script."""
    output = command(SIBLING_SCRIPTS / "bench-effects", snapshot.directory, "--ranking")
    return [json.loads(line) for line in output.splitlines()]


def workload_tag(workload):
    """Name the content overrides, for example `launch-synthetic-blank`."""
    labels = []

    for key, value in sorted(workload.items()):
        name = key.removeprefix("WM_BENCH_").lower()
        labels.append(f"{name}-{value}")

    return "-".join(labels)


def hostname_hash():
    return hashlib.sha256(socket.gethostname().encode()).hexdigest()[:8]


def collect_sections(quick, size, revision, runs, resources, desktop):
    """Return report sections from the title through the fixed effects table."""
    today = datetime.date.today()
    title = f"# wm Phase 1 {'quick check' if quick else 'baseline'} · {today} · {hostname_hash()}"
    effect_rows = [row for row in desktop if "cold_max" in row]

    return [
        title,
        markdown.TIMING_WARNING,
        markdown.machine_summary(size, revision),
        *markdown.latency_section(runs),
        *markdown.noise_section(runs),
        *markdown.motion_cpu_lines(runs),
        *markdown.resources_section(resources),
        *markdown.effects_section(effect_rows),
    ]


def destination(quick, size, workload):
    name = f"{datetime.date.today()}-{hostname_hash()}-{size}-desktop{'-quick' if quick else ''}"

    if workload:
        name += "-" + workload_tag(workload)

    return BENCHMARK_DIRECTORY / f"{name}.md"


def write_cost_ranking(machine, ranking, competitors):
    label = os.environ.get("WM_BENCH_LABEL", "Desktop benchmark")
    sp.run(
        [
            sys.executable,
            DESKTOP_TOOLS / "cost_ranking.py",
            machine,
            "--output",
            ranking,
            "--label",
            label,
            *(["--competitors"] if competitors else []),
        ],
        check=True,
    )


def publish(quick, size, snapshot, runs, resources, desktop, sections, competitors):
    """Write the machine-readable JSON, cost ranking and Markdown atomically."""
    workload = resources["content_overrides"]
    dest = destination(quick, size, workload)
    dest.parent.mkdir(parents=True, exist_ok=True)

    if workload:
        sections.insert(1, f"Workload: {workload_tag(workload)}")

    machine = dest.with_suffix(".json")
    scratch = dest.with_suffix(".tmp")
    machine_data = dict(
        binaries_sha256=snapshot.binary_hashes(),
        resources=resources,
        latency={run.name: run.result for run in runs},
        desktop=desktop,
        desktop_hdr=True,
        desktop_scaled=True,
        content=workload,
    )
    scratch.write_text(json.dumps(machine_data, indent=2) + "\n")
    scratch.replace(machine)

    if quick or workload:
        ranking = dest.with_name(dest.stem + "-ranking.md")
    else:
        ranking = dest.with_name("cost-ranking.md")

    write_cost_ranking(machine, ranking, competitors)
    sections.append(
        f"[Desktop operation percentiles, weighted costs and p99 spread]({ranking.name})"
    )
    sections.append(f"[Machine-readable results and measured binary hashes]({machine.name})")
    scratch.write_text("\n\n".join(sections) + "\n")
    scratch.replace(dest)
    print(dest)


def report(quick, out, snapshot, *, competitors=False):
    """Run every benchmark and publish the report."""
    size = os.environ.get("WM_BENCH_SIZE", DEFAULT_SIZE)
    revision = snapshot.revision()

    if quick and os.environ.get("WM_BENCH_RENDERER"):
        sp.run([sys.executable, SIBLING_SCRIPTS / "bench-gpu", snapshot.wm_bench], check=True)
        return

    runner = BenchRunner(snapshot.wm_bench, out, size)

    if quick:
        idle_script = SIBLING_SCRIPTS / "bench-output-color"
        sp.run([idle_script, snapshot.directory, "idle"], check=True)

    resources = runner.run("resources")
    runs = idle_and_load_runs(runner, quick, resources["content_overrides"])
    grab_runs, stock_drag_rows = drag_runs(runner, quick)
    runs.extend(grab_runs)
    desktop = run_desktop_report(snapshot.wm_bench, out, quick) + stock_drag_rows
    desktop.extend(run_effects_report(snapshot))
    sections = collect_sections(quick, size, revision, runs, resources, desktop)
    publish(quick, size, snapshot, runs, resources, desktop, sections, competitors)


def make_stage2_report(snapshot, renderers, count, repeats, rows, *, expanded=False):
    machine = dict(
        host=hostname_hash(), kernel=platform.release(), cpus=sorted(os.sched_getaffinity(0))
    )
    return dict(
        schema=2,
        expanded=expanded,
        revision=snapshot.revision(),
        machine=machine,
        recorded_at=datetime.datetime.now(datetime.timezone.utc).isoformat(),
        samples=count,
        repeats=repeats,
        renderers=renderers,
        rows=rows,
        binary_bytes=(snapshot.directory / "wm").stat().st_size,
        binaries_sha256=snapshot.binary_hashes(),
    )


def write_report(destination, result):
    report = tempfile.NamedTemporaryFile(mode="w", dir=destination.parent, delete=False)
    temporary = Path(report.name)

    try:
        with report:
            json.dump(result, report, indent=2, allow_nan=False)
            report.write("\n")

        temporary.replace(destination)
    finally:
        temporary.unlink(missing_ok=True)

    print(destination, file=sys.stderr)


def record_rows(destination, result, rows, *, keep_checkpoint):
    with tempfile.NamedTemporaryFile(
        mode="w",
        dir=destination.parent,
        prefix=f".{destination.name}-",
        suffix=".partial.jsonl",
        buffering=1,
        delete=False,
    ) as checkpoint:
        print(f"Stage 2 checkpoint: {checkpoint.name}", file=sys.stderr, flush=True)
        metadata = {key: value for key, value in result.items() if key != "rows"}
        checkpoint.write(json.dumps(metadata, allow_nan=False) + "\n")

        for row in rows:
            checkpoint.write(json.dumps(row, allow_nan=False) + "\n")
            result["rows"].append(row)

    write_report(destination, result)

    if not keep_checkpoint:
        Path(checkpoint.name).unlink()
