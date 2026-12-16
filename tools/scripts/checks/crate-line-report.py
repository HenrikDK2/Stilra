#!/usr/bin/env python3
"""Non-blocking crate size table: Rust src lines per crate at head versus the PR base.

Counts come from `stilra-dev crate-sizes`, the same rule as `check-guards`. The head
binary runs in both trees, so the base is counted with the same counter. Always exits 0.
"""

import os
import subprocess
import sys
from pathlib import Path

DEFAULT_TARGET = 25_000


def count(tool, cwd):
    result = subprocess.run(
        [tool, "crate-sizes"], cwd=cwd, capture_output=True, text=True, check=True
    )
    rows = {}
    for line in result.stdout.splitlines():
        if not line.strip():
            continue
        directory, lines, target, source = line.split("\t")
        rows[directory] = (int(lines), int(target), source)
    return rows


def render(head, base):
    lines = ["## Crate size (Rust src lines)", ""]
    lines += [
        "| Crate | Lines | Base | Change | Target | Status |",
        "| --- | ---: | ---: | ---: | ---: | --- |",
    ]
    names = sorted(set(head) | set(base), key=lambda n: (-head.get(n, (0,))[0], n))
    total_head = total_base = 0
    for name in names:
        now, target, source = head.get(name, (0, DEFAULT_TARGET, "default"))
        before = base.get(name, (0,))[0]
        total_head += now
        total_base += before
        change = now - before
        shown = f"{change:+d}" if change else "0"
        note = "new" if name not in base else ("removed" if name not in head else "")
        if now > target:
            note = "over target"
        target_text = f"{target} ({source})"
        lines.append(
            f"| {name} | {now} | {before} | {shown} | {target_text} | {note} |"
        )
    lines.append(
        f"| **Total** | {total_head} | {total_base} | {total_head - total_base:+d} | | |"
    )
    lines += [
        "",
        (
            "Advisory only: counts are raw `src/` lines, as in `check-guards`. "
            "Base is the PR base SHA; the change is against it."
        ),
        "",
    ]
    return "\n".join(lines)


def main():
    tool = Path(sys.argv[1] if len(sys.argv) > 1 else ".target/debug/stilra-dev")
    base_root = Path(sys.argv[2] if len(sys.argv) > 2 else ".")
    head = count(str(tool.resolve()), ".")
    base = count(str(tool.resolve()), base_root)
    return render(head, base)


if __name__ == "__main__":
    try:
        text = main()
    except Exception as error:  # noqa: BLE001 non-blocking: report and succeed
        text = f"## Crate size (Rust src lines)\n\nUnavailable: {error}\n"
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(text)
    else:
        print(text, end="")
    sys.exit(0)
