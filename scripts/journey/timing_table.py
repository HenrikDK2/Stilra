"""Per-run timing table for the journey summary: wall time split into run phases."""

from pathlib import Path

# Rows printed inline; the full table goes to journey-timings.txt beside the build output.
SHOWN = 15


def rows(phases):
    table = []

    for label, split in phases.items():
        elapsed = split.get("wall", 0.0)
        status = split.get("status", 0)
        setup = split.get("setup", 0.0)
        body = split.get("case", 0.0)
        teardown = split.get("teardown", 0.0)
        # Sandbox start, Python imports and process exit sit outside the worker's own phases.
        overhead = max(0.0, elapsed - setup - body - teardown)
        verdict = "ok" if not status else f"FAIL({status})"
        cores = split.get("cpu", 0.0) / elapsed if elapsed else 0.0
        table.append((elapsed, label, setup, body, teardown, overhead, cores, verdict))

    table.sort(reverse=True)

    return table


def render(table):
    columns = " ".join(f"{name:>6}" for name in ("wall", "setup", "case", "down", "other"))
    header = f"{'run':44} {columns} {'cores':>5}  result"
    lines = [header]

    for elapsed, label, setup, body, teardown, overhead, cores, verdict in table:
        lines.append(
            f"{label[:44]:44} {elapsed:6.1f} {setup:6.1f} {body:6.1f} {teardown:6.1f} "
            f"{overhead:6.1f} {cores:5.2f}  {verdict}"
        )

    return lines


def report(target, phases, wall, build):
    """Print the slowest runs and keep the whole table in `journey-timings.txt`."""
    table = rows(phases)
    lines = render(table)
    busy = sum(row[0] for row in table)
    footer = (
        f"build {build:.0f} s, suite wall {wall:.1f} s, summed run time {busy:.1f} s "
        f"over {len(table)} runs"
    )
    path = Path(target) / "journey-timings.txt"
    path.write_text("\n".join([*lines, footer]) + "\n")

    print("\n".join(lines[: SHOWN + 1]))

    if len(table) > SHOWN:
        print(f"... {len(table) - SHOWN} faster runs in {path}")

    print(footer, flush=True)
