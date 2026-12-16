#!/usr/bin/env python3
"""Count journey skips apart from passes.

Reads logs (arguments, or stdin) containing `journey-skip: <case>: needs <cap>: <why>`
lines, prints each skip and a one-line total, and writes the total to the GitHub step
summary when available. A skip is never a pass: exit status is 0 only so the caller
decides; pass --fail-on-skip to make any skip fail (smoke and release gates).
"""

import argparse
import os
import re
import sys
from pathlib import Path

MARK = re.compile(r"^journey-skip: (?P<case>[^:]+): needs (?P<cap>[^:]+): (?P<why>.*)$")


def skips(text):
    return [m.groupdict() for line in text.splitlines() if (m := MARK.match(line))]


def summary(found):
    if not found:
        return "journey skips: 0"
    lines = [f"journey skips: {len(found)} (SKIPPED, not passed)"]
    lines += [f"  {s['case']}: needs {s['cap']}: {s['why']}" for s in found]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="*")
    parser.add_argument("--fail-on-skip", action="store_true")
    args = parser.parse_args()
    texts = [Path(p).read_text(errors="replace") for p in args.logs] or [
        sys.stdin.read()
    ]
    found = [s for text in texts for s in skips(text)]
    report = summary(found)
    print(report)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a") as out:
            out.write(f"```\n{report}\n```\n")
    return 1 if found and args.fail_on_skip else 0


if __name__ == "__main__":
    raise SystemExit(main())
