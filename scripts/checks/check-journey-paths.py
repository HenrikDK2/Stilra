#!/usr/bin/env python3
"""Fail when journey selection cannot map a tracked path or a map pattern is stale.

An unmapped path, a binary missing from [boot] or a compositor source path missing from [wm]
makes journey selection fall back to the full suite, so new top-level files, packages, binaries
and compositor modules must be mapped to "all", case patterns or [] (no journeys).
Case patterns that match no case fail too: a renamed case must not silently drop coverage.
"""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "journey"))

import changed_cases  # noqa: E402
import crate_graph  # noqa: E402
import journey_paths  # noqa: E402


def stale(table, cases, label):
    issues = []

    for key, value in table.items():
        if value == journey_paths.ALL:
            continue

        if not isinstance(value, list):
            issues.append(f'{label} {key}: value must be "all" or a list of case patterns')
            continue

        issues.extend(
            f"{label} {key}: pattern {pattern!r} matches no journey case"
            for pattern in value
            if not journey_paths.expand([pattern], cases)
        )

    return issues


def problems(files, cases, data, graph):
    patterns, paths, boot, wm = data
    issues = []

    for path in files:
        if journey_paths.inert(path, patterns) or journey_paths.harness(path):
            continue

        package = crate_graph.owner(graph, path)

        if package is None:
            if journey_paths.entry(path, paths) is None:
                issues.append(f"{path}: no entry in {journey_paths.MAP.name}; map it")
        elif path.startswith(journey_paths.WM_SRC + "/") and path.endswith(".rs"):
            if journey_paths.entry(path, wm) is None:
                issues.append(f"{path}: no [wm] tag in {journey_paths.MAP.name}")

    issues.extend(
        f"[boot] {package.name}: binary package has no entry"
        for package in graph.values()
        if package.bins and package.name not in boot and package.name != journey_paths.WM
    )

    for label, table in (("[paths]", paths), ("[boot]", boot), ("[wm]", wm)):
        issues.extend(stale(table, cases, label))

    return issues


def main():
    files = subprocess.check_output(["git", "ls-files"], text=True).split()
    issues = problems(files, changed_cases.case_names(), journey_paths.load(), crate_graph.load())

    for issue in issues:
        print(issue)

    return 1 if issues else 0


if __name__ == "__main__":
    sys.exit(main())
