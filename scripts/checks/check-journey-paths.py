#!/usr/bin/env python3
"""Fail when a tracked path has no entry in scripts/journey/journey-paths.toml.

An unmapped path makes journey selection fall back to the full suite, so new top-level
files, packages or scripts must be mapped to "all", case patterns or [] (no journeys).
Case patterns that match no case fail too: a renamed case must not silently drop coverage.
"""

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "journey"))

import changed_cases  # noqa: E402
import journey_paths  # noqa: E402


def problems(files, cases, data):
    patterns, paths = data
    issues = [
        f'{path}: no entry in {journey_paths.MAP.name}; map it to cases, "all" or []'
        for path in files
        if not journey_paths.inert(path, patterns)
        and not journey_paths.harness(path)
        and journey_paths.entry(path, paths) is None
    ]

    for key, value in paths.items():
        if value == journey_paths.ALL:
            continue

        if not isinstance(value, list):
            issues.append(f'{key}: value must be "all" or a list of case patterns')
            continue

        issues.extend(
            f"{key}: pattern {pattern!r} matches no journey case"
            for pattern in value
            if not journey_paths.expand([pattern], cases)
        )

    return issues


def main():
    files = subprocess.check_output(["git", "ls-files"], text=True).split()
    issues = problems(files, changed_cases.case_names(), journey_paths.load())

    for issue in issues:
        print(issue)

    return 1 if issues else 0


if __name__ == "__main__":
    sys.exit(main())
