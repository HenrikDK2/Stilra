#!/usr/bin/env python3
"""Non-blocking Actions cache usage: size per key prefix against the 10 GB repository limit.

Needs GH_TOKEN with actions:read and GITHUB_REPOSITORY (owner/name). Always exits 0.
A key prefix is the key without its last hyphen-separated segment (usually a hash).
"""

import os
import subprocess
import sys
from collections import defaultdict

LIMIT_BYTES = 10 * 1024**3  # GitHub's repository cache limit: 10 GiB


def gib(size):
    return f"{size / 1024**3:.2f} GiB"


def caches(repository):
    result = subprocess.run(
        [
            "gh",
            "api",
            "--paginate",
            f"repos/{repository}/actions/caches?per_page=100",
            "--jq",
            ".actions_caches[] | [.key, .size_in_bytes] | @tsv",
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    rows = []
    for line in result.stdout.splitlines():
        if line.strip():
            key, size = line.split("\t")
            rows.append((key, int(size)))
    return rows


def prefix(key):
    head, sep, _ = key.rpartition("-")
    return head if sep else key


def render(rows):
    totals = defaultdict(lambda: [0, 0])
    for key, size in rows:
        totals[prefix(key)][0] += 1
        totals[prefix(key)][1] += size
    total = sum(size for _, size in rows)
    lines = ["## Actions cache usage", ""]
    lines += ["| Key prefix | Entries | Size |", "| --- | ---: | ---: |"]
    for name, (entries, size) in sorted(totals.items(), key=lambda i: -i[1][1]):
        lines.append(f"| `{name}` | {entries} | {gib(size)} |")
    lines += [
        "",
        (
            f"Total: {len(rows)} entries, {gib(total)} of {gib(LIMIT_BYTES)} limit "
            f"({100 * total / LIMIT_BYTES:.1f}%)."
        ),
        "",
    ]
    return "\n".join(lines)


def main():
    repository = os.environ["GITHUB_REPOSITORY"]
    return render(caches(repository))


if __name__ == "__main__":
    try:
        text = main()
    except Exception as error:  # noqa: BLE001 non-blocking: report and succeed
        text = f"## Actions cache usage\n\nUnavailable: {error}\n"
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(text)
    else:
        print(text, end="", file=sys.stdout)
    sys.exit(0)
