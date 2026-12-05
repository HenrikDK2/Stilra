#!/usr/bin/env python3
"""Require a docs/performance.md update on branches that record a measured performance change.

A commit records a measurement when its message contains a before -> after pair
with a unit, for example "9.95 -> 1.85 ms" or "PSS 29 MiB -> 0.8 MiB".
The branch (commits since it left main) passes when one of its commits changes
docs/performance.md, or when a commit carries the trailer
"Perf-doc: <why the finding is not generic>".
"""

import re
import subprocess
import sys

PERFORMANCE_DOC = "docs/performance.md"

UNIT = r"(?:ns|µs|us|ms|s|B|KiB|MiB|GiB|KB|MB|GB|%|fps|Hz|wakeups?/s)"
NUMBER = r"\d[\d.,]*"

# A number, optionally its unit, an arrow, a number, and a unit on at least one side.
MEASUREMENT = re.compile(
    rf"{NUMBER}\s*{UNIT}\s*(?:->|→)\s*{NUMBER}"
    rf"|{NUMBER}\s*(?:->|→)\s*{NUMBER}\s*{UNIT}(?![A-Za-z])"
)

EXEMPTION = re.compile(r"^Perf-doc:\s*\S", re.MULTILINE)


def git(*arguments):
    return subprocess.check_output(["git", *arguments], text=True)


def branch_commits():
    """Return (sha, message) for commits on HEAD that main does not have."""
    try:
        base = git("merge-base", "HEAD", "main").strip()
    except subprocess.CalledProcessError:
        return []

    log = git("log", "--no-merges", "--format=%H%x00%B%x01", f"{base}..HEAD")
    commits = []

    for record in log.split("\x01"):
        if not record.strip():
            continue

        sha, message = record.strip("\n").split("\x00", 1)
        commits.append((sha, message))

    return commits


def touches_performance_doc(sha):
    changed = git("diff-tree", "--no-commit-id", "--name-only", "-r", sha).split()
    return PERFORMANCE_DOC in changed


# File paths, source files and Rust paths do not belong in generic rules.
SPECIFIC_NAME = re.compile(r"\b[\w-]+\.(?:rs|py|toml|md)\b|::|\b(?:src|libs|crates|scripts)/")


def specific_rule_lines():
    """Return rule lines in the performance doc that name files or functions."""
    flagged = []

    with open(PERFORMANCE_DOC, encoding="utf-8") as doc:
        for number, line in enumerate(doc, start=1):
            if line.startswith("- ") and SPECIFIC_NAME.search(line):
                flagged.append(number)

    return flagged


def main():
    flagged = specific_rule_lines()

    if flagged:
        lines = ", ".join(str(number) for number in flagged)
        print(
            f"perf doc: {PERFORMANCE_DOC} lines {lines} name files or functions. "
            "Write rules as principles any component can apply."
        )
        return 1

    commits = branch_commits()
    measured = [sha for sha, message in commits if MEASUREMENT.search(message)]

    if not measured:
        return 0

    if any(EXEMPTION.search(message) for _, message in commits):
        return 0

    if any(touches_performance_doc(sha) for sha, _ in commits):
        return 0

    short = ", ".join(sha[:7] for sha in measured)
    print(
        f"perf doc: commits {short} record a measured change, but no branch commit updates "
        f"{PERFORMANCE_DOC}. Add the generic lesson or evidence there, or add the trailer "
        "'Perf-doc: <why it is not generic>' to a commit."
    )

    return 1


if __name__ == "__main__":
    sys.exit(main())
