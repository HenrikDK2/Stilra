#!/usr/bin/env python3
"""Summarize measured commands; GitHub job status remains the verification result."""

import json
import math
import os
import sys
from pathlib import Path


def report(path):
    lines = ["## Command costs", ""]
    if not path.is_file():
        return "\n".join([*lines, "No command measurements were recorded.", ""])
    rows = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    lines += [
        "| Phase | Wall seconds | Child CPU seconds | Largest child RSS MiB | Exit |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for row in rows:
        if row.get("schema_version") != 1:
            raise ValueError("unsupported command measurement schema")
        values = [
            row[key]
            for key in (
                "wall_seconds",
                "child_user_seconds",
                "child_system_seconds",
                "child_peak_rss_kib",
            )
        ]
        if not all(
            isinstance(value, (int, float)) and math.isfinite(value) and value >= 0
            for value in values
        ):
            raise ValueError("invalid command resource measurement")
        phase = str(row["phase"]).replace("|", "\\|").replace("\n", " ")
        wall, user, system, rss = values
        lines.append(
            f"| {phase} | {wall:.3f} | {user + system:.3f} | {rss / 1024:.1f} | {row['exit_code']} |"
        )
    lines += [
        "",
        (
            "RSS is the largest reaped child process, not simultaneous aggregate memory. "
            "Nested phases overlap; neither wall nor child CPU times may be added. "
            "Queue time, complete job duration and aggregate runner minutes come from Actions job metadata. "
            "Test discovery, counts, skips and failures remain in the preserved command logs."
        ),
        "",
    ]
    return "\n".join(lines)


def main():
    path = Path(
        sys.argv[1] if len(sys.argv) > 1 else ".target/logs/command-metrics.jsonl"
    )
    text = report(path)
    print(text, end="")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a") as output:
            output.write(text)


if __name__ == "__main__":
    main()
