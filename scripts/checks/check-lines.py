#!/usr/bin/env python3
"""Fail if a tracked source file exceeds 300 code lines.

Files listed in scripts/checks/line-limit-exempt ("<lines> <path>") predate the rule:
they may not grow past the recorded size and must leave the list once split.
"""

from pathlib import Path
import sys

from lint_cache import LintCache
from quality_sources import working_files

LIMIT = 300
EXEMPT = Path("scripts/checks/line-limit-exempt")


def count(path):
    try:
        source = path.read_text()
    except UnicodeDecodeError:
        return None

    comment = "//" if path.suffix == ".rs" else "#"

    return sum(
        1 for line in source.splitlines() if line.strip() and not line.lstrip().startswith(comment)
    )


def is_source(path):
    if not path.is_file() or path == EXEMPT:
        return False

    if path.suffix in (".rs", ".py", ".sh"):
        return True

    if path.parent.name == "scripts":
        with path.open("rb") as stream:
            return stream.read(2) == b"#!"

    return False


def check(cache, files):
    exempt = {}

    for line in EXEMPT.read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            size, path = line.split(maxsplit=1)
            exempt[path] = int(size)

    sources = [Path(name) for name in files if is_source(Path(name))]
    counts = cache.per_file("lines", sources, cache.version("check-lines.py"), count)
    bad = []

    for source, lines in counts.items():
        path = str(source)
        cap = exempt.get(path, LIMIT)

        if lines is None:
            continue

        if lines > cap:
            why = f"exempt at {cap}, may not grow" if path in exempt else f"limit {LIMIT}"
            bad.append(f"{path}: {lines} code lines ({why}); split by concern; never compact")
        elif path in exempt and lines <= LIMIT:
            bad.append(
                f"{path}: now {lines} lines; remove it from scripts/checks/line-limit-exempt"
            )

    for path in sorted(set(exempt).difference(files)):
        bad.append(f"{path}: listed in scripts/checks/line-limit-exempt but gone; remove the line")

    if bad:
        sys.exit("line limit:\n  " + "\n  ".join(bad))

    print(f"line limit ok ({len(files)} files, {len(exempt)} exempt)")


if __name__ == "__main__":
    cache = LintCache()
    check(cache, working_files("packages", "libs", "scripts"))
    cache.flush()
