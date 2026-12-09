#!/usr/bin/env python3
"""One call instead of an rg -> sed -> sed chain: hits with context, bounded to 8 KiB.

    scripts/dev/explore.py PATTERN [PATH...] [--ctx N] [--per-file N] [--glob G] [--files]

Prints a summary line (hit counts per file, most hits first) then, per file, the first
`--per-file` hits (default 3) with `--ctx` lines (default 3) of context, line-numbered like
`read.py`. Output stops at 8 KiB with the number of files left out: narrow PATTERN, PATH or
--glob instead of printing more. `--files` prints only the summary. Several PATTERNs: `a|b`.
For known line ranges use `read.py FILE:START-END FILE2:START-END`.
"""

import argparse
import re
import subprocess
import sys

LIMIT = 8000


def search(pattern, paths, glob):
    command = ["rg", "-c", "--no-heading", "-e", pattern]
    command += ["--glob", glob] if glob else []
    done = subprocess.run(command + paths, capture_output=True, text=True)
    counts = []

    for line in done.stdout.splitlines():
        name, _, count = line.rpartition(":")

        if name:
            counts.append((name, int(count)))

    return sorted(counts, key=lambda item: (-item[1], item[0]))


def block(path, pattern, ctx, per_file):
    """First `per_file` hits of `path` with context, as numbered lines."""
    command = ["rg", "-n", "-C", str(ctx), "-m", str(per_file), "--no-heading", "-e", pattern, path]
    done = subprocess.run(command, capture_output=True, text=True)
    lines = []

    for line in done.stdout.splitlines():
        found = re.match(r"^(\d+)([:-])(.*)$", line)

        if found:
            number, mark, text = found.groups()
            lines.append(f"{number:>6}{'*' if mark == ':' else ' '} {text[:200]}")
        elif line == "--":
            lines.append("   ...")

    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("pattern")
    parser.add_argument("paths", nargs="*", default=["."])
    parser.add_argument("--ctx", type=int, default=3)
    parser.add_argument("--per-file", type=int, default=3)
    parser.add_argument("--glob")
    parser.add_argument("--files", action="store_true")
    args = parser.parse_args()
    counts = search(args.pattern, args.paths, args.glob)

    if not counts:
        sys.exit("no hits")

    total = sum(count for _, count in counts)
    summary = ", ".join(f"{name} ({count})" for name, count in counts[:25])
    more = f" +{len(counts) - 25} files" if len(counts) > 25 else ""
    print(f"{total} hits in {len(counts)} files: {summary}{more}")

    if args.files:
        return

    used = len(summary)
    omitted = 0

    for index, (name, _) in enumerate(counts):
        text = block(name, args.pattern, args.ctx, args.per_file)
        chunk = f"== {name}\n{text}\n"

        if used + len(chunk) > LIMIT:
            omitted = len(counts) - index
            break

        print(chunk, end="")
        used += len(chunk)

    if omitted:
        print(f"[{omitted} more files not shown (8 KiB): narrow PATTERN, PATH or --glob]")


if __name__ == "__main__":
    main()
