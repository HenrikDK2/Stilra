#!/usr/bin/env python3
"""Keep docs linked and links unbroken.

1. Every tracked file under docs/ must be reachable by markdown links from
   AGENTS.md or docs/architecture.md, followed transitively. A non-markdown
   file also counts when scripts/, the justfile, packages/, libs/ or a reachable doc
   names its path (relative to that doc).
   Delete docs that nothing links to (git keeps history).
2. No tracked markdown file may contain a broken relative link.
"""

from pathlib import Path
import re
import subprocess
import sys

ROOT_DOCS = ["AGENTS.md", "docs/architecture.md"]

# Files `just bench` and scripts/bench/bench-competitors write: dated reports and
# their JSON records. They are generated, so no doc needs to link them.
GENERATED_PATTERNS = [
    re.compile(r"docs/benchmarks/\d{4}-\d{2}-\d{2}-[^/]+\.(md|json)"),
]

# Directories whose files may name docs by path without linking them.
CODE_REFERENCE_ROOTS = ["scripts", "packages", "libs", ".justfile"]

INLINE_LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
REFERENCE_LINK = re.compile(r"^\s{0,3}\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+.*)?$", re.MULTILINE)
FENCED_BLOCK = re.compile(r"^(```|~~~).*?^\1", re.MULTILINE | re.DOTALL)
INLINE_CODE = re.compile(r"`[^`\n]*`")
EXTERNAL_TARGET = re.compile(r"^([a-zA-Z][a-zA-Z0-9+.-]*:|#|//)")


def tracked_files():
    output = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        text=True,
    )
    return [path for path in output.splitlines() if Path(path).is_file()]


def link_targets(markdown):
    """Return the relative link targets of a markdown text, code excluded."""
    prose = FENCED_BLOCK.sub("", markdown)
    prose = INLINE_CODE.sub("", prose)
    targets = INLINE_LINK.findall(prose) + REFERENCE_LINK.findall(prose)
    relative = [target for target in targets if not EXTERNAL_TARGET.match(target)]

    return [target.split("#")[0].split("?")[0] for target in relative]


def normalized(source, target):
    joined = Path(source).parent / target
    parts = []

    for part in joined.parts:
        if part == "..":
            if parts:
                parts.pop()
        elif part != ".":
            parts.append(part)

    return "/".join(parts)


def broken_links(markdown_files):
    broken = []

    for source in markdown_files:
        text = Path(source).read_text(errors="replace")

        for target in link_targets(text):
            if not target or target.startswith("/"):
                continue

            if not Path(normalized(source, target)).exists():
                broken.append(f"{source}: {target}")

    return broken


def referenced_by_code(files, candidates):
    """Return the docs paths named by scripts/, the justfile or packages/ and libs/."""
    names = set()

    for path in files:
        is_code = any(path == root or path.startswith(root + "/") for root in CODE_REFERENCE_ROOTS)

        if not is_code:
            continue

        try:
            text = Path(path).read_text()
        except UnicodeDecodeError:
            continue

        names.update(doc for doc in candidates if doc in text)

    return names


def reachable_docs(files):
    """Follow links from the root docs; return every repo path reached."""
    reached = set()
    queue = [root for root in ROOT_DOCS if Path(root).is_file()]

    while queue:
        source = queue.pop()

        if source in reached:
            continue

        reached.add(source)

        if not source.endswith(".md"):
            continue

        for target in link_targets(Path(source).read_text(errors="replace")):
            if not target or target.startswith("/"):
                continue

            destination = normalized(source, target)

            if Path(destination).is_file():
                queue.append(destination)
            elif Path(destination).is_dir():
                prefix = destination.rstrip("/") + "/"
                queue.extend(path for path in files if path.startswith(prefix))

    return reached


def named_by_reachable_docs(candidates, reached):
    """Return files whose path relative to a reachable doc appears in its text."""
    names = set()

    for source in reached:
        if not source.endswith(".md"):
            continue

        text = Path(source).read_text(errors="replace")
        directory = Path(source).parent

        for path in candidates:
            relative = Path(path)

            if not relative.is_relative_to(directory):
                continue

            if str(relative.relative_to(directory)) in text:
                names.add(path)

    return names


def unreachable_docs(files):
    reached = reachable_docs(files)
    orphans = [
        path
        for path in files
        if path.startswith("docs/")
        and path not in reached
        and not any(pattern.fullmatch(path) for pattern in GENERATED_PATTERNS)
    ]
    candidates = [path for path in orphans if not path.endswith(".md")]

    if not candidates:
        return orphans

    named = referenced_by_code(files, candidates) | named_by_reachable_docs(candidates, reached)

    return [path for path in orphans if path not in named]


def main():
    files = tracked_files()
    markdown_files = [path for path in files if path.endswith(".md")]
    problems = []

    orphans = unreachable_docs(files)

    if orphans:
        problems.append(
            "docs not linked from AGENTS.md or docs/architecture.md (link or delete):\n  "
            + "\n  ".join(orphans)
        )

    broken = broken_links(markdown_files)

    if broken:
        problems.append("broken relative links:\n  " + "\n  ".join(broken))

    if problems:
        sys.exit("\n".join(problems))


if __name__ == "__main__":
    main()
