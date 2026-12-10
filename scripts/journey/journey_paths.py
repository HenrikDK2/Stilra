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
3. A path inside a workspace crate: tests/examples/benches select nothing; otherwise the
   crate's reverse dependencies (Cargo manifests, `crate_graph.py`) give the binaries it
   reaches, and each selects the cases that boot it (`[boot]`). The compositor selects by
   source module (`[wm]` tags): the touched module, or for a dependency change the modules
   that name a reached crate.
4. Any other path: the longest `[paths]` prefix, "all" or case-name patterns (fnmatch).
A path or binary no entry matches selects the full suite; `scripts/checks/check-journey-paths.py`
fails lint on such a path, so the map stays complete.
"""

import argparse
import fnmatch
import sys
import tomllib
from pathlib import Path

import changed_cases
import crate_graph
import crate_symbols

MAP = Path(__file__).with_name("journey-paths.toml")
ALL = "all"
PRODUCT_TESTS = ("tests/", "examples/", "benches/")
WM = "wm"
WM_SRC = "packages/wm/wm/src"
UNMAPPED = "has no entry in"


def load(path=MAP):
    data = tomllib.loads(path.read_text())

    return data["inert"], data["paths"], data["boot"], data["wm"]


def inert(path, patterns):
    return any(fnmatch.fnmatch(path, pattern) for pattern in patterns)


def covers(key, path):
    if "*" in key:
        return fnmatch.fnmatch(path, key)

    return path == key or path.startswith(key.rstrip("/") + "/")


def entry(path, table):
    """Most specific key of `table` covering `path`, or None."""
    return max((key for key in table if covers(key, path)), key=len, default=None)


def harness(path):
    absolute = (changed_cases.REPO / path).resolve()

    return absolute.suffix == ".py" and absolute.parent in changed_cases.SEARCH


def expand(patterns, cases):
    return {case for case in cases for pattern in patterns if fnmatch.fnmatch(case, pattern)}


def tagged(path, wm, cases):
    """(case set, None) or (None, reason) for one compositor source path."""
    key = entry(path, wm)

    if key is None:
        return None, f"{path} {UNMAPPED} [wm] of {MAP.name}"

    if wm[key] == ALL:
        return None, f"{path} runs all ([wm] {key})"

    return expand(wm[key], cases), None


def source_files(root, package):
    """Product Rust sources of one package, repo-relative."""
    base = root / package.dir

    return [
        str(file.relative_to(root))
        for file in base.rglob("*.rs")
        if not file.relative_to(base).as_posix().startswith(PRODUCT_TESTS)
        and "target" not in file.relative_to(base).parts
    ]


def reached_cases(path, package, graph, cases, data, root):
    """(case set, None) or (None, reason) for a path inside workspace package `package`."""
    boot, wm = data[2], data[3]
    relative = path[len(package.dir) + 1 :]

    if relative.startswith(PRODUCT_TESTS):
        return set(), None

    owner_of = {}

    for name in sorted(crate_graph.reverse(graph, {package.name})):
        for file in source_files(root, graph[name]):
            owner_of[file] = name

    scanned = crate_symbols.scan(root, owner_of)
    own = {file: scanned[file] for file, name in owner_of.items() if name == package.name}
    # A source file changes the names it declares; any other file changes the whole crate.
    names = crate_symbols.reach(own, [path] if path in own else list(own))
    names = names or crate_symbols.reach(own, list(own))
    others = {f: v for f, v in scanned.items() if f not in own}
    direct = crate_symbols.mentions(others, names)
    first = {owner_of[file] for file in direct}
    reached = crate_graph.reverse(graph, first) | {package.name}
    chosen = set()

    for name in sorted(reached):
        if not graph[name].bins:
            continue

        if name == WM:
            if package.name == WM:
                files = {path}
            elif WM in first:
                files = {file for file in direct if owner_of[file] == WM}
            else:
                idents = {n.replace("-", "_") for n in graph[WM].deps & reached}
                wm_scanned = {f: v for f, v in others.items() if owner_of[f] == WM}
                files = crate_symbols.mentions(wm_scanned, idents)

            for file in sorted(files):
                found, reason = tagged(file, wm, cases)

                if reason:
                    return None, f"{reason} (via {path})"

                chosen |= found
        elif name in boot:
            chosen |= expand(boot[name], cases)
        else:
            return None, f"{name} {UNMAPPED} [boot] of {MAP.name} (via {path})"

    return chosen, None


def select(changes, cases, data=None, graph=None, root=None):
    """Return (cases or None for the full suite, reason)."""
    data = data or load()
    root = root or crate_graph.REPO
    graph = graph or crate_graph.load(root)
    chosen = set()
    local = []

    for path in sorted(changes):
        if inert(path, data[0]):
            continue

        if harness(path):
            local.append(path)
            continue

        package = crate_graph.owner(graph, path)

        if package:
            found, reason = reached_cases(path, package, graph, cases, data, root)
        elif (key := entry(path, data[1])) is None:
            found, reason = None, f"{path} {UNMAPPED} {MAP.name}"
        elif data[1][key] == ALL:
            found, reason = None, f"{path} runs all ({key})"
        else:
            found, reason = expand(data[1][key], cases), None

        if reason:
            return None, reason

        chosen |= found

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
