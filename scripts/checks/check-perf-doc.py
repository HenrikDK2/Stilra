#!/usr/bin/env python3
"""Keep the performance rules short and require a branch update for measured changes.

A commit records a measurement when its message contains a before -> after pair
with a unit, for example "9.95 -> 1.85 ms" or "PSS 29 MiB -> 0.8 MiB".
The branch (commits since it left main) passes when one of its commits changes
the Performance section of docs/performance/performance.md, or when a commit carries the trailer
"Perf-doc: <why the finding is not generic>".
"""

import re
import subprocess
import sys
from pathlib import Path

PERFORMANCE_DOC = "docs/performance/performance.md"
MAX_WORDS = 900
MAX_BULLET_CHARS = 300
EVIDENCE_DESTINATION = "Put numbers in the commit message or docs/performance/benchmarks."

UNIT = r"(?:ns|µs|us|ms|s|B|KiB|MiB|GiB|KB|MB|GB|%|fps|Hz|wakeups?/s)"
NUMBER = r"\d[\d.,]*"

# A number, optionally its unit, an arrow, a number, and a unit on at least one side.
MEASUREMENT = re.compile(
    rf"{NUMBER}\s*{UNIT}\s*(?:->|→)\s*{NUMBER}"
    rf"|{NUMBER}\s*(?:->|→)\s*{NUMBER}\s*{UNIT}(?![A-Za-z])"
)

EXEMPTION = re.compile(r"^Perf-doc:\s*\S", re.MULTILINE)
DOC_VALUE = rf"[+−-]?{NUMBER}(?:/[+−-]?{NUMBER})*(?:\s*{UNIT})?"
DOC_EVIDENCE = re.compile(rf"{DOC_VALUE}\s*(?:->|→)\s*{DOC_VALUE}")
BULLET = re.compile(r"^\s*(?:[-+*]|\d+[.)])\s+")
TABLE_CELL = r"\s*:?-+:?\s*"
TABLE_SEPARATOR = re.compile(rf"^\s*(?=.*\|)\|?{TABLE_CELL}(?:\|{TABLE_CELL})*\|?\s*$")


def git(*arguments):
    return subprocess.check_output(["git", *arguments], text=True, stderr=subprocess.DEVNULL)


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


def performance_rules(markdown):
    """Return the Performance section, including its subheadings."""
    section = re.search(r"^# Performance\n(.*?)(?=^#{1,2} |\Z)", markdown, re.M | re.S)
    return section.group(1).strip() if section else ""


def touches_performance_doc(sha):
    status = git("diff", "--no-renames", "--name-status", f"{sha}^", sha, "--", PERFORMANCE_DOC)

    if not status or status.startswith("D"):
        return False

    after = performance_rules(git("show", f"{sha}:{PERFORMANCE_DOC}"))
    before = (
        ""
        if status.startswith("A")
        else performance_rules(git("show", f"{sha}^:{PERFORMANCE_DOC}"))
    )

    return bool(after) and after != before


# File paths, source files and Rust paths do not belong in generic rules.
MARKDOWN_LINK = re.compile(r"\]\([^)]*\)")
SPECIFIC_NAME = re.compile(r"\b[\w-]+\.(?:rs|py|toml|md)\b|::|\b(?:src|libs|crates|scripts)/")


def doc_errors(doc):
    """Yield fixes for rules that exceed the short-form limits."""
    word_count = len(doc.split())

    if word_count > MAX_WORDS:
        yield f"{word_count} words exceeds {MAX_WORDS}. Merge or trim rules. {EVIDENCE_DESTINATION}"

    for number, line in enumerate(doc.splitlines(), start=1):
        if TABLE_SEPARATOR.fullmatch(line):
            yield f"line {number} starts a table. Remove the table. {EVIDENCE_DESTINATION}"

        if DOC_EVIDENCE.search(line):
            yield f"line {number} has before/after numbers. {EVIDENCE_DESTINATION}"

        if BULLET.match(line):
            if len(line) > MAX_BULLET_CHARS:
                yield (
                    f"line {number} exceeds {MAX_BULLET_CHARS} characters. "
                    f"Shorten the bullet. {EVIDENCE_DESTINATION}"
                )

            if SPECIFIC_NAME.search(MARKDOWN_LINK.sub("]", line)):
                yield f"line {number} names files or functions. Use component-neutral rules."


def main(cache=None):
    path = Path(PERFORMANCE_DOC)

    def inspect(source):
        rules = performance_rules(source.read_text(encoding="utf-8"))
        return list(doc_errors(rules)) if rules else ["Restore the Performance section."]

    errors = (
        inspect(path)
        if cache is None
        else cache.per_file("perf-doc", [path], cache.version("check-perf-doc.py"), inspect)[path]
    )

    if errors:
        for error in errors:
            print(f"perf doc: {PERFORMANCE_DOC}: {error}")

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
        f"the Performance section of {PERFORMANCE_DOC}. Add a generic rule there or the trailer "
        "'Perf-doc: <why it is not generic>' to a commit."
    )

    return 1


if __name__ == "__main__":
    sys.exit(main())
