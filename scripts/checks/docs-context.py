#!/usr/bin/env python3
"""Dependency-free Markdown heading discovery and documentation budget audit."""

import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LIMIT = 8192


def documents():
    return [ROOT / "AGENTS.md", *sorted((ROOT / "docs").rglob("*.md"))]


def headings(lines):
    fence = None

    for i, line in enumerate(lines):
        marker = re.match(r"^\s{0,3}(`{3,}|~{3,})", line)

        if marker:
            token = marker.group(1)

            if fence is None:
                fence = token
            elif token[0] == fence[0] and len(token) >= len(fence):
                fence = None

            continue

        if fence is None:
            match = re.match(r"^(#{1,6})\s+(.+?)\s*$", line)

            if match:
                yield i, len(match[1]), match[2]


def sections(lines):
    hs = list(headings(lines))

    if not hs:
        yield 1, len(lines), "(document)"
    elif hs[0][0]:
        yield 1, hs[0][0], "(preamble)"

    for index, (start, _, title) in enumerate(hs):
        end = hs[index + 1][0] if index + 1 < len(hs) else len(lines)
        yield start + 1, end, title


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    find = sub.add_parser("find", help="Search headings and filenames; print ranges only")
    find.add_argument("query")
    check = sub.add_parser("check", help="Audit docs without loading content into agent context")
    check.add_argument("--strict-size", action="store_true")
    args = parser.parse_args()
    size_issues = line_issues = missing = 0

    for path in documents():
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines(keepends=True)
        relative = path.relative_to(ROOT)

        if args.command == "check" and len(lines) > 150:
            print(f"LINES {relative}: {len(lines)} > 150")
            line_issues += 1

        for start, end, title in sections(lines):
            size = len("".join(lines[start - 1 : end]).encode())

            if args.command == "find":
                if all(
                    word in f"{relative} {title}".casefold()
                    for word in args.query.casefold().split()
                ):
                    print(f"{relative}:{start}-{end} {title} ({size} B)")
            elif size > LIMIT:
                print(f"SIZE {relative}:{start}-{end} {title}: {size} B")
                size_issues += 1

        if args.command == "check":
            for target in sorted(set(re.findall(r"\]\(([^\s)]+)\)", text))):
                if "://" in target or target.startswith(("#", "mailto:")):
                    continue

                dest = target.split("#", 1)[0]

                if dest and not (path.parent / dest).exists():
                    print(f"LINK {relative}: {target} (missing target)")
                    missing += 1

    if args.command == "check":
        print(f"Summary: {line_issues} line, {size_issues} size, {missing} missing-link findings")
        return int(bool(line_issues or (args.strict_size and size_issues)))

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
