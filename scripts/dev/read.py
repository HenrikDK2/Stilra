"""Print numbered lines with a default limit on source reads."""

import argparse
from itertools import islice
from pathlib import Path
import sys

USAGE = "usage: read.py [--all] FILE [START [END]]"
HINT = "Use just outline or just show, or run just read --all <file>."


def main():
    parser = argparse.ArgumentParser(
        usage="read.py [--all] FILE [START [END]]",
        epilog="Argument order: FILE first, then line numbers (read.py src/lib.rs 10 80).",
    )
    parser.add_argument("--all", action="store_true")
    parser.add_argument("file", type=Path)
    parser.add_argument("start", nargs="?", type=int)
    parser.add_argument("end", nargs="?", type=int)
    args = parser.parse_args()

    if args.file.name.isdigit() and not args.file.exists():
        sys.exit(f"{USAGE}; got a line number where FILE belongs: put FILE first.")

    start = args.start if args.start is not None else 1

    if start < 1 or (args.end is not None and args.end < start):
        sys.exit("Line numbers must be positive and in ascending order.")

    if args.all and args.start is not None:
        sys.exit("--all takes a file without line numbers.")

    if args.end is not None and args.end - start + 1 > 200:
        sys.exit(f"Range exceeds 200 lines. {HINT}")

    try:
        with args.file.open(encoding="utf-8", errors="replace") as source:
            lines = islice(source, start - 1, args.end)

            if not args.all:
                limit = 150 if args.start is None else 200
                lines = list(islice(lines, limit + 1))

                if len(lines) > limit:
                    sys.exit(f"Read exceeds {limit} lines. {HINT}")

            for number, line in enumerate(lines, start):
                print(f"{number:6}\t{line}", end="" if line.endswith("\n") else "\n")
    except (OSError, ValueError) as error:
        sys.exit(str(error))


if __name__ == "__main__":
    main()
