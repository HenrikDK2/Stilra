#!/usr/bin/env python3
"""Print the architecture layout entries that match a word, with parents and children.

    just layout panel dbus

Replaces reading the layout tree in docs/architecture/architecture-layout-*.md to find
where one crate or component lives. The tree is split over several parts; each part's
first fenced block continues the previous one.
"""

from pathlib import Path
import sys

LAYOUT_PARTS = "docs/architecture/architecture-layout-*.md"


def layout_lines():
    """Return the lines of the first fenced block of every layout part, in order."""
    lines = []

    for part in sorted(Path(".").glob(LAYOUT_PARTS)):
        text = part.read_text().splitlines()
        fence = [index for index, line in enumerate(text) if line.startswith("```")]

        if len(fence) >= 2:
            lines.extend(text[fence[0] + 1 : fence[1]])

    return lines


def indent(line):
    return len(line) - len(line.lstrip())


def children(lines, index):
    """Return the indexes of the lines nested under lines[index]."""
    end = index + 1

    while end < len(lines) and indent(lines[end]) > indent(lines[index]):
        end += 1

    return range(index + 1, end)


def parents(lines, index):
    """Return the indexes of the enclosing lines, outermost first."""
    chain = []
    level = indent(lines[index])

    for earlier in range(index - 1, -1, -1):
        if indent(lines[earlier]) < level:
            chain.append(earlier)
            level = indent(lines[earlier])

    return reversed(chain)


def main(words):
    lines = layout_lines()
    keep = set()

    for index, line in enumerate(lines):
        if any(word.lower() in line.lower() for word in words):
            keep.update(parents(lines, index), [index], children(lines, index))

    if not keep:
        sys.exit(f"No layout entry matches {' '.join(words)}. Search {LAYOUT_PARTS}.")

    for index in sorted(keep):
        print(lines[index])


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("usage: layout <word>...")

    main(sys.argv[1:])
