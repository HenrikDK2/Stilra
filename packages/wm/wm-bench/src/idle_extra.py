"""bench-idle scenarios with their own phases and tables (not `idle_scenarios.Load` mixes).

Each entry maps a scenario name to a module with `MODES`, `run(mode, runs, window, directory)`
returning (plain rows, profiled row), `HEADER`, `table(label, rows)` and `evidence(label,
profiled)`. Limits are checked and written like the `Load` scenarios (`idle_report`).
"""

from pathlib import Path

from bench_deadline import scenario_deadline
import idle_report
import idle_notification
import idle_roundtrip

EXTRA = {"workspace-roundtrip": idle_roundtrip, "notification": idle_notification}


def skipped(name):
    return None


def run(name, runs, window, limits, directory):
    """All modes of one extra scenario: (table lines, evidence, failures, entries, saved)."""
    module = EXTRA[name]
    lines, evidence, failures, entries, saved = [module.HEADER], [], [], {}, {}

    for mode in module.MODES:
        label = f"{name}/{mode}"

        with scenario_deadline(int(window) * (runs + 1) + 120, label=f"bench-idle {label}"):
            plain, profiled = module.run(mode, runs, window, Path(directory) / f"{name}-{mode}")

        lines.append(module.table(label, plain))
        evidence += module.evidence(label, profiled)
        failures += idle_report.check(label, plain, limits)
        entries[label] = idle_report.baseline(plain)
        saved[label] = plain + [profiled]

    return lines, evidence, failures, entries, saved
