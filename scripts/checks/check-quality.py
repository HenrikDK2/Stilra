#!/usr/bin/env python3
"""Gate readability regressions by file and rule. Use --fix to insert missing blank lines."""

import argparse
import ast
import hashlib
import json
from collections import Counter, defaultdict
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from quality_sources import source_files
from quality_spacing import python_spacing, rust_spacing

BASELINE = Path("scripts/checks/quality-baseline")
CACHE = Path(".target/lint/quality.json")
BLANK_LINE_RULES = {"packed-items", "body-spacing"}
ITEM = re.compile(
    r"(?:pub(?:\([^)]*\))?\s+)?(?:async\s+|unsafe\s+|const\s+|extern\s+)*"
    r"(?:fn|struct|enum|trait|impl|mod|type|use|const|static|union|macro_rules)\b|#\[|///"
)
# Mask literals and comments while retaining offsets for line reporting.
RUST_LITERAL = re.compile(
    r'//[^\n]*|/\*.*?\*/|(?:b?r)(?P<hash>\#*)".*?"(?P=hash)'
    r'|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\\n])\'',
    re.DOTALL,
)
API_ITEM = re.compile(r"\b(?:fn\s+\w+(?:\s*<[^;{}]*?>)?\s*\(|struct\s+\w+[^;{(]*\{)")
API_NAME = re.compile(r"(?:^|,)\s*(?:pub(?:\([^)]*\))?\s+|mut\s+)?([a-zA-Z])\s*:(?!:)")
ALLOWED_NAMES = set("xyzwhijn")


def rust_issues(source):
    masked = RUST_LITERAL.sub(lambda match: re.sub(r"[^\n]", " ", match[0]), source)
    previous = ""
    macro_depth = 0
    source_lines = source.splitlines()

    for number, line in enumerate(masked.splitlines(), 1):
        content = line.lstrip()
        item_line = source_lines[number - 1] if not content else line

        if previous in {"}", "};"} and ITEM.match(item_line):
            yield "packed-items", number
        elif previous == "    }" and item_line.startswith("    ") and ITEM.match(item_line[4:]):
            yield "packed-items", number

        if statement_count(content) >= 2:
            yield "multi-statement", number

        declaration = re.search(r"\bmacro_rules!\s*\w+\s*([({\[])", content)

        if declaration or macro_depth:
            body = content[declaration.start(1) :] if declaration else content
            macro_depth += sum(body.count(char) for char in "({[")
            macro_depth -= sum(body.count(char) for char in ")}]")

            if (declaration and macro_depth == 0) or "=>{" in body:
                yield "unformatted-macro", number

        previous = line.rstrip()

    for number in rust_spacing(source, masked):
        yield "body-spacing", number

    yield from api_names(masked)


def statement_count(line):
    """Ignore array lengths and repeats, including nested array types."""
    if line.count(";") < 2:
        return line.count(";")

    brackets = 0
    statements = 0

    for char in line:
        if char == "[":
            brackets += 1
        elif char == "]":
            brackets = max(0, brackets - 1)
        elif char == ";" and brackets == 0:
            statements += 1

    return statements


def api_names(masked):
    for item in API_ITEM.finditer(masked):
        opening = item[0][-1]
        closing = ")" if opening == "(" else "}"
        depth = 1
        end = item.end()

        while end < len(masked) and depth:
            char = masked[end]
            depth += (char == opening) - (char == closing)
            end += 1

        parameters = masked[item.end() : end]

        for name in API_NAME.finditer(parameters):
            if name[1] not in ALLOWED_NAMES:
                yield "single-letter-api", masked.count("\n", 0, item.end() + name.start(1)) + 1


def python_issues(source):
    lines = source.splitlines()

    for node in ast.walk(ast.parse(source)):
        for _, siblings in ast.iter_fields(node):
            if not isinstance(siblings, list):
                continue

            for index, item in enumerate(siblings):
                if not isinstance(item, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                    continue

                first = min([item.lineno, *(entry.lineno for entry in item.decorator_list)])

                if (index or item.col_offset == 0) and first > 1 and lines[first - 2].strip():
                    yield "packed-items", first

    for number in python_spacing(source):
        yield "body-spacing", number


def python_statements(paths):
    """Count even legacy violations ignored by the normal Ruff check."""
    files = [str(path) for path in paths if path.suffix != ".rs"]
    found = defaultdict(list)

    if files:
        output = subprocess.check_output(
            [
                "ruff",
                "check",
                "--isolated",
                "--select",
                "E701,E702,E703",
                "--exit-zero",
                "--output-format",
                "json",
                *files,
            ],
            text=True,
        )

        for issue in json.loads(output):
            path = Path(issue["filename"]).relative_to(Path.cwd())
            found[path].append(("multi-statement", issue["location"]["row"]))

    return found


def inspect_source(path, source):
    scan = rust_issues if path.suffix == ".rs" else python_issues
    issues = list(scan(source))
    lines = source.splitlines(keepends=True)

    for number, line in enumerate(lines, 1):
        if len(line.rstrip("\r\n")) > 100:
            issues.append(("long-line", number))

    return issues


def inspect(path, fix):
    with path.open(newline="") as stream:
        source = stream.read()

    issues = inspect_source(path, source)
    lines = source.splitlines(keepends=True)
    gaps = {number for rule, number in issues if rule in BLANK_LINE_RULES}

    if fix and gaps:
        for number in sorted(gaps, reverse=True):
            newline = "\r\n" if lines[number - 1].endswith("\r\n") else "\n"
            lines.insert(number - 1, newline)

        path.write_bytes("".join(lines).encode())
        return inspect(path, False)

    return issues


def checker_version():
    version = hashlib.sha256(sys.version.encode())
    version.update(Path(__file__).read_bytes())
    version.update(Path(__file__).with_name("quality_spacing.py").read_bytes())

    return version.hexdigest()


def read_cache(version):
    try:
        cached_version, entries = json.loads(CACHE.read_text())
    except (OSError, ValueError):
        return {}

    return entries if cached_version == version and isinstance(entries, dict) else {}


def write_cache(version, entries):
    CACHE.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.NamedTemporaryFile(dir=CACHE.parent, delete=False) as stream:
        temporary = Path(stream.name)

        try:
            stream.write(json.dumps([version, entries]).encode())
            stream.close()
            temporary.replace(CACHE)
        finally:
            temporary.unlink(missing_ok=True)


def cached_issues(paths):
    version = checker_version()
    previous = read_cache(version)
    entries = {}

    for path in paths:
        with path.open(newline="") as stream:
            source = stream.read()

        digest = hashlib.sha256(source.encode()).hexdigest()
        name = str(path)
        cached_digest, issues = previous.get(name, (None, None))

        if digest != cached_digest:
            issues = inspect_source(path, source)

        entries[name] = [digest, issues]
        yield path, issues

    if entries != previous:
        try:
            write_cache(version, entries)
        except OSError:
            pass


def read_baseline():
    limits = {}

    for line in BASELINE.read_text().splitlines():
        count, rule, path = line.split(maxsplit=2)
        limits[path, rule] = int(count)

    return limits


def write_baseline(counts):
    BASELINE.write_text(
        "".join(f"{count} {rule} {path}\n" for (path, rule), count in sorted(counts.items()))
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--baseline", action="store_true", help="record all current counts")
    modes.add_argument("--update", action="store_true", help="lower existing limits")
    modes.add_argument("--fix", action="store_true", help="insert missing blank lines")
    parser.add_argument("paths", nargs="*", help="with --fix: only fix these files")
    args = parser.parse_args()

    # Fixing named files only, so agents never touch modules they do not own.
    if args.fix and args.paths:
        for name in args.paths:
            inspect(Path(name), True)

        return 0

    counts = Counter()
    locations = defaultdict(list)
    paths = list(source_files())

    findings = ((path, inspect(path, True)) for path in paths) if args.fix else cached_issues(paths)

    for path, issues in findings:
        for rule, number in sorted(issues):
            key = str(path), rule
            counts[key] += 1
            locations[key].append(str(number))

    for path, issues in python_statements(paths).items():
        for rule, number in issues:
            key = str(path), rule
            counts[key] += 1
            locations[key].append(str(number))

    if args.baseline:
        write_baseline(counts)
        return 0

    limits = read_baseline()

    if args.update:
        write_baseline(
            {key: min(count, limits[key]) for key, count in counts.items() if key in limits}
        )

    failed = False

    for (path, rule), count in sorted(counts.items()):
        cap = limits.get((path, rule), 0)

        if count > cap:
            print(f"{path}: {rule} {count} > {cap} (lines {', '.join(locations[path, rule])})")
            failed = True

    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
