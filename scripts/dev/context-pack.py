#!/usr/bin/env python3
"""Context pack for a work-package brief: what a worker would otherwise explore, in <= 6 KB.

    scripts/dev/context-pack.py PATH... [--symbol NAME]... [--limit BYTES]

Per path (file or directory): line count (flagged near the file limit), public API outline
(Rust `pub` items and `impl` heads, Python top-level `def`/`class`), the crate to test
(`test-crates -p NAME`) and the journey selection line. Per `--symbol`: files naming it, with
counts. The lead pastes the output into the brief (`.agents/p2-analysis.md` section 8: Phase
3 package recipe), so the worker starts from facts instead of whole-file reads.
"""

import argparse
from pathlib import Path
import re
import subprocess
import sys

REPO = Path(__file__).resolve().parents[2]
SOURCE = (".rs", ".py")
RUST_API = re.compile(
    r"^\s*(pub(\([a-z]+\))? (unsafe )?(async )?"
    r"(fn|struct|enum|trait|type|const|static|mod) |impl\b)"
)
PY_API = re.compile(r"^(async def|def|class) ")
FILE_LIMIT = 300
PER_FILE = 25


def files_of(path):
    target = REPO / path

    if target.is_dir():
        return sorted(p for p in target.rglob("*") if p.suffix in SOURCE and p.is_file())

    return [target] if target.is_file() else []


def outline(text, suffix):
    pattern = RUST_API if suffix == ".rs" else PY_API
    rows = []

    for number, line in enumerate(text.splitlines(), 1):
        if pattern.match(line):
            rows.append(f"{number}: {line.strip().rstrip('{').strip()[:110]}")

    return rows


def crate_of(path):
    """Package name of the nearest Cargo.toml above PATH, or None."""
    current = (REPO / path).resolve()

    for folder in [current, *current.parents]:
        manifest = folder / "Cargo.toml"

        if folder == REPO:
            return None

        if manifest.is_file():
            found = re.search(r'(?m)^name\s*=\s*"([^"]+)"', manifest.read_text(encoding="utf-8"))

            return found.group(1) if found else None

    return None


def journeys(paths):
    """Selection summary plus the selected case names (journey_paths.py: summary on stderr)."""
    command = [sys.executable, str(REPO / "scripts/journey/journey_paths.py"), *paths]
    result = subprocess.run(command, cwd=REPO, capture_output=True, text=True, check=False)
    summary = [line for line in result.stderr.splitlines() if line.startswith("journey selection")]
    cases = result.stdout.split()
    shown = " ".join(cases[:12]) + (f" +{len(cases) - 12}" if len(cases) > 12 else "")

    return f"{(summary or ['journey selection: unavailable'])[0][:240]}: {shown}"


def callers(symbol):
    command = ["git", "grep", "-c", "-w", symbol, "--", "*.rs", "*.py"]
    result = subprocess.run(command, cwd=REPO, capture_output=True, text=True, check=False)
    counts = []

    for line in result.stdout.splitlines():
        name, _, count = line.rpartition(":")
        counts.append((int(count), name))

    counts.sort(reverse=True)
    shown = ", ".join(f"{name} {count}" for count, name in counts[:8])
    more = f", +{len(counts) - 8} files" if len(counts) > 8 else ""

    return f"{symbol}: {sum(c for c, _ in counts)} hits in {len(counts)} files: {shown}{more}"


def pack(paths, symbols):
    lines = ["## Files (lines, public API)"]
    crates = set()

    for path in paths:
        for file in files_of(path):
            text = file.read_text(encoding="utf-8", errors="replace")
            count = text.count("\n")
            flag = " NEAR LIMIT" if count >= FILE_LIMIT * 0.85 else ""
            lines.append(f"{file.relative_to(REPO)} ({count} lines{flag})")
            api = outline(text, file.suffix)
            lines += [f"  {row}" for row in api[:PER_FILE]]

            if len(api) > PER_FILE:
                lines.append(f"  ... {len(api) - PER_FILE} more items")

            crates.add(crate_of(file.relative_to(REPO)))

    crates.discard(None)
    lines.append("## Checks")

    if crates:
        lines.append("test-crates " + " ".join(f"-p {name}" for name in sorted(crates)))

    lines.append(journeys(paths))

    if symbols:
        lines.append("## Callers")
        lines += [callers(symbol) for symbol in symbols]

    return lines


def bounded(lines, limit):
    out, used = [], 0

    for index, line in enumerate(lines):
        if used + len(line) + 1 > limit:
            out.append(f"... truncated: {len(lines) - index} more lines (narrow the paths)")
            break

        out.append(line)
        used += len(line) + 1

    return out


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("paths", nargs="+")
    parser.add_argument("--symbol", action="append", default=[])
    parser.add_argument("--limit", type=int, default=6144)
    args = parser.parse_args(argv)
    missing = [path for path in args.paths if not files_of(path)]

    if missing:
        print(f"no source files: {' '.join(missing)}", file=sys.stderr)

        return 2

    print("\n".join(bounded(pack(args.paths, args.symbol), args.limit)))

    return 0


if __name__ == "__main__":
    sys.exit(main())
