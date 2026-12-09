#!/usr/bin/env python3
"""Keep docs linked and links unbroken.

1. Every tracked file under docs/ must be reachable by markdown links from
   AGENTS.md or docs/architecture/architecture.md, followed transitively. A non-markdown
   file also counts when scripts/, the justfile, packages/, libs/ or a reachable doc
   names its path (relative to that doc).
   Delete docs that nothing links to (git keeps history).
2. No tracked markdown file may contain a broken relative link.
"""

from pathlib import Path
import re
import sys

from lint_cache import LintCache
from quality_sources import working_files

ROOT_DOCS = ["AGENTS.md", "docs/architecture/architecture.md"]

# Files `just bench` and scripts/bench/bench-competitors write: reports and
# their JSON records. They are generated, so no doc needs to link them.
GENERATED_PATTERNS = [
    re.compile(r"docs/performance/benchmarks(?:/.*)?"),
]

# Directories whose files may name docs by path without linking them.
CODE_REFERENCE_ROOTS = ["scripts", "packages", "libs", ".justfile"]

# A repo-relative docs/ path in any tracked text file (not `../docs/` or `x/docs/`).
DOC_PATH = re.compile(r"(?<![\w/.-])docs/(?:[\w.-]+/)*[\w-]+(?:\.[A-Za-z0-9]+)?")

INLINE_LINK = re.compile(r"\]\(\s*<?([^)\s>]+)>?(?:\s+\"[^\"]*\")?\s*\)")
REFERENCE_LINK = re.compile(r"^\s{0,3}\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+.*)?$", re.MULTILINE)
FENCED_BLOCK = re.compile(r"^(```|~~~).*?^\1", re.MULTILINE | re.DOTALL)
INLINE_CODE = re.compile(r"`[^`\n]*`")
PROVENANCE = re.compile(
    r"\((?:owner|user)(?: rule|,? \d{4}-\d{2}-\d{2}|,? \d{2}:\d{2})[^)]*\)", re.IGNORECASE
)
EXTERNAL_TARGET = re.compile(r"^([a-zA-Z][a-zA-Z0-9+.-]*:|#|//)")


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


def broken_links(markdown_files, probes):
    broken = []

    for source in markdown_files:
        text = probes.read(source, errors="replace")

        for target in link_targets(text):
            if not target or target.startswith("/"):
                continue

            if not probes.record("exists", normalized(source, target)):
                broken.append(f"{source}: {target}")

    return broken


def referenced_by_code(files, candidates, probes):
    """Return the docs paths named by scripts/, the justfile or packages/ and libs/."""
    names = set()

    for path in files:
        is_code = any(path == root or path.startswith(root + "/") for root in CODE_REFERENCE_ROOTS)

        if not is_code:
            continue

        try:
            text = probes.read(path)
        except UnicodeDecodeError:
            continue

        names.update(doc for doc in candidates if doc in text)

    return names


def reachable_docs(files, probes):
    """Follow links from the root docs; return every repo path reached."""
    reached = set()
    queue = [root for root in ROOT_DOCS if probes.record("is_file", root)]

    while queue:
        source = queue.pop()

        if source in reached:
            continue

        reached.add(source)

        if not source.endswith(".md"):
            continue

        for target in link_targets(probes.read(source, errors="replace")):
            if not target or target.startswith("/"):
                continue

            destination = normalized(source, target)

            if probes.record("is_file", destination):
                queue.append(destination)
            elif probes.record("is_dir", destination):
                prefix = destination.rstrip("/") + "/"
                queue.extend(path for path in files if path.startswith(prefix))

    return reached


def named_by_reachable_docs(candidates, reached, probes):
    """Return files whose path relative to a reachable doc appears in its text."""
    names = set()

    for source in reached:
        if not source.endswith(".md"):
            continue

        text = probes.read(source, errors="replace")
        directory = Path(source).parent

        for path in candidates:
            relative = Path(path)

            if not relative.is_relative_to(directory):
                continue

            if str(relative.relative_to(directory)) in text:
                names.add(path)

    return names


def unreachable_docs(files, probes):
    reached = reachable_docs(files, probes)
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

    named = referenced_by_code(files, candidates, probes)
    named.update(named_by_reachable_docs(candidates, reached, probes))

    return [path for path in orphans if path not in named]


def dangling_doc_paths(files, probes):
    """Return `file: path` for every named docs/ path that does not exist.

    Catches scripts, recipes, hooks, comments and docs that still name a doc after a
    move or deletion. The generated benchmarks directory, wildcards and `<placeholder>` paths
    are skipped.
    """
    dangling = []

    for path in files:
        try:
            text = probes.read(path)
        except UnicodeDecodeError:
            continue

        for match in DOC_PATH.finditer(text):
            reference = match.group(0)
            following = text[match.end() : match.end() + 1]

            if following in ("*", "<", "{", "$") or any(
                pattern.fullmatch(reference) for pattern in GENERATED_PATTERNS
            ):
                continue

            if not probes.record("exists", reference):
                dangling.append(f"{path}: {reference}")

    return sorted(set(dangling))


def provenance_tags(markdown_files, probes):
    """Instruction docs state rules directly; who asked and when belongs in git."""
    tagged = []

    for source in markdown_files:
        if source.startswith(".agents/"):
            continue

        text = INLINE_CODE.sub("", probes.read(source, errors="replace"))

        for number, line in enumerate(text.splitlines(), 1):
            if PROVENANCE.search(line):
                tagged.append(f"{source}:{number}")

    return tagged


def problems_in(files, probes):
    markdown_files = [path for path in files if path.endswith(".md")]
    problems = []

    tagged = provenance_tags(markdown_files, probes)

    if tagged:
        problems.append(
            "provenance tags like '(owner rule)' or '(owner, <date>)' in docs "
            "(state the rule; history lives in git):\n  " + "\n  ".join(tagged)
        )

    dangling = dangling_doc_paths(files, probes)

    if dangling:
        problems.append(
            "paths under docs/ that do not exist (point at the new location):\n  "
            + "\n  ".join(dangling)
        )

    orphans = unreachable_docs(files, probes)

    if orphans:
        problems.append(
            "docs not linked from AGENTS.md or docs/architecture/architecture.md "
            "(link or delete):\n  " + "\n  ".join(orphans)
        )

    broken = broken_links(markdown_files, probes)

    if broken:
        problems.append("broken relative links:\n  " + "\n  ".join(broken))

    return problems


def check(cache, names):
    files = [path for path in names if Path(path).is_file()]
    key = [cache.version("check-docs.py"), files]
    problems = cache.graph("docs", key, lambda probes: problems_in(files, probes))

    if problems:
        sys.exit("\n".join(problems))


if __name__ == "__main__":
    cache = LintCache()
    check(cache, working_files())
    cache.flush()
