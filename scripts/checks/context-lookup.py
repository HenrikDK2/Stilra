#!/usr/bin/env python3
"""Read-only, bounded Markdown lookup; no dependencies or generated index."""

import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
HEADING = re.compile(r"^#{1,6}\s+(.+)$")


def kind(path):
    n = path.name

    if n.startswith("architecture-layout-"):
        return "layout"

    if n.startswith("journey-coverage-map-") or n.startswith("journey-case-notes-"):
        return "journey"

    if n.startswith("trace-"):
        return "trace"

    return "spec"


def headings(lines):
    fence = None

    for i, line in enumerate(lines):
        marker = re.match(r"^\s*(`{3,}|~{3,})", line)

        if marker:
            token = marker[1]

            if fence is None:
                fence = token
            elif token[0] == fence[0] and len(token) >= len(fence):
                fence = None

            continue

        if fence is None:
            match = HEADING.match(line)

            if match:
                yield i, len(line.split()[0]), match[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("query", nargs="*")
    parser.add_argument("--kind", choices=["layout", "journey", "trace", "spec"])
    parser.add_argument("--limit", type=int, default=8, help="maximum matching rows")
    parser.add_argument("--offset", type=int, default=0)
    parser.add_argument("--section", metavar="DOC:LINE", help="print complete enclosing section")
    args = parser.parse_args()

    if args.section:
        if args.query:
            parser.error("choose query or --section")

        try:
            name, number = args.section.rsplit(":", 1)
            path = (ROOT / name).resolve()

            if not path.is_relative_to(DOCS.resolve()) or path.suffix != ".md":
                raise ValueError()

            lines = path.read_text().splitlines()
            pos = int(number) - 1

            if not 0 <= pos < len(lines):
                raise ValueError()
        except (ValueError, OSError):
            parser.error("invalid document or line")

        hs = list(headings(lines))
        start, depth, _ = next((h for h in reversed(hs) if h[0] <= pos), (0, 0, ""))
        end = next((i for i, d, _ in hs if i > start and d <= depth), len(lines))
        print(f"{name}:{start + 1}-{end}")
        print("\n".join(lines[start:end]))
        return

    if not args.query or args.limit < 1 or args.offset < 0:
        parser.error("query and positive limit required")

    query = " ".join(args.query).casefold()
    terms = list(dict.fromkeys(re.findall(r"[\w-]+", query)))

    if not terms:
        parser.error("query must contain searchable text")

    matches = []

    for path in sorted(DOCS.glob("*.md")):
        if args.kind and kind(path) != args.kind:
            continue

        lines = path.read_text().splitlines()
        hs = {i: title for i, _, title in headings(lines)}
        title = ""

        for i, line in enumerate(lines):
            title = hs.get(i, title)

            if not line.strip():
                continue

            body = line.casefold()
            context = (title + " " + path.stem).casefold()
            hits = sum(t in body for t in terms)

            if not hits:
                continue

            covered = sum(t in body or t in context for t in terms)
            score = 10 * covered + 4 * hits + (12 if query in body else 0)
            matches.append((-score, str(path.relative_to(ROOT)), i + 1, title, line.strip()))

    matches.sort()

    for _, name, n, title, line in matches[args.offset : args.offset + args.limit]:
        print(f"{name}:{n} [{title}] {line[:240]}" + (" …" if len(line) > 240 else ""))

    print(
        f"{len(matches)} matches; showing "
        f"{min(args.limit, max(0, len(matches) - args.offset))} from offset {args.offset}. "
        "Expand with --section DOC:LINE."
    )


if __name__ == "__main__":
    main()
