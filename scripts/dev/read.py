"""Print numbered lines with a default limit on source reads.

`read.py FILE [START [END]]` or, in one call, `read.py FILE:START-END FILE2:START-END ...`
(8 KiB in total; a bare `FILE:START` reads 80 lines).
"""

import argparse
from itertools import islice
from pathlib import Path
import re
import sys

USAGE = "usage: read.py [--all] FILE [START [END]]"
HINT = "Use just outline or just show, or run just read --all <file>."


SPEC = re.compile(r"^(.+):(\d+)(?:-(\d+))?$")
LIMIT = 8000


def multi(specs):
    """Several FILE:START[-END] ranges in one call, bounded to 8 KiB in total."""
    used = 0

    for spec in specs:
        path, first, last = SPEC.match(spec).groups()
        first = int(first)
        last = int(last) if last else first + 79

        if last < first or last - first + 1 > 200:
            sys.exit(f"{spec}: ranges are ascending and at most 200 lines. {HINT}")

        try:
            with open(path, encoding="utf-8", errors="replace") as source:
                lines = list(islice(source, first - 1, last))
        except OSError as error:
            sys.exit(str(error))

        text = f"== {path}:{first}-{first + len(lines) - 1}\n" + "".join(
            f"{number:6}\t{line.rstrip(chr(10))[:240]}\n"
            for number, line in enumerate(lines, first)
        )

        if used + len(text) > LIMIT:
            sys.exit(f"8 KiB reached before {spec}: split the call or narrow the ranges.")

        print(text, end="")
        used += len(text)


def main():
    if len(sys.argv) > 1 and all(SPEC.match(arg) for arg in sys.argv[1:]):
        return multi(sys.argv[1:])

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
