#!/usr/bin/env python3
"""Select the journey cases a set of changed paths needs, from `journey-paths.toml`.

    scripts/journey/journey_paths.py [--ref REF] [--all] [PATH...]

Prints one case per line, `--all` for the full suite or `--none` when nothing is affected;
the reason goes to stderr. Without paths it reads the branch's changes since the merge base
with REF (default origin/main). `--all` forces the full suite. `scripts/dev/merge`, `just gate
--changed` and `just journey --changed` share this selection.

Rules, first match wins per path:
1. Inert paths (docs, agent notes, Markdown) select nothing.
2. Python modules of the harness (scripts/journey, scripts/fixtures, scripts/lib) select the
   cases whose implementation imports them (`changed_cases.py`); harness core selects all.
3. The longest `[paths]` prefix in the map: "all", or case-name patterns (fnmatch).
A path no entry matches selects the full suite; `scripts/checks/check-journey-paths.py`
fails lint on such a path, so the map stays complete.
"""

import argparse
import fnmatch
import sys
import tomllib
from pathlib import Path

import changed_cases

MAP = Path(__file__).with_name("journey-paths.toml")
ALL = "all"


def load(path=MAP):
    data = tomllib.loads(path.read_text())

    return data["inert"], data["paths"]


def inert(path, patterns):
    return any(fnmatch.fnmatch(path, pattern) for pattern in patterns)


def entry(path, paths):
    """Longest map prefix covering `path`, or None."""
    keys = [key for key in paths if path == key or (key.endswith("/") and path.startswith(key))]

    return max(keys, key=len, default=None)


def harness(path):
    absolute = (changed_cases.REPO / path).resolve()

    return absolute.suffix == ".py" and absolute.parent in changed_cases.SEARCH


def expand(patterns, cases):
    return {case for case in cases for pattern in patterns if fnmatch.fnmatch(case, pattern)}


def select(changes, cases, data=None):
    """Return (cases or None for the full suite, reason)."""
    patterns, paths = data or load()
    chosen = set()
    local = []

    for path in sorted(changes):
        if inert(path, patterns):
            continue

        if harness(path):
            local.append(path)
            continue

        key = entry(path, paths)

        if key is None:
            return None, f"{path} has no entry in {MAP.name}"

        if paths[key] == ALL:
            return None, f"{path} runs all ({key})"

        chosen |= expand(paths[key], cases)

    if local:
        found, reason = changed_cases.select(local, cases)

        if reason:
            return None, reason

        chosen.update(found)

    return [case for case in cases if case in chosen], f"{len(chosen)} cases from the map"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--ref", default="origin/main")
    parser.add_argument("--all", action="store_true")
    parser.add_argument("paths", nargs="*")
    args = parser.parse_args(argv)
    cases = changed_cases.case_names()

    if args.all:
        chosen, reason = None, "--all"
    else:
        changes = args.paths or sorted(changed_cases.touched(args.ref))
        chosen, reason = select(changes, cases)

    total = len(cases) if chosen is None else len(chosen)
    print(f"journey selection: {total}/{len(cases)} cases; {reason}", file=sys.stderr)
    print("--all" if chosen is None else "\n".join(chosen) or "--none")

    return 0


if __name__ == "__main__":
    sys.exit(main())
