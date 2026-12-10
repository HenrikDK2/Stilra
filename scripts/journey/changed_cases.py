"""Expand `--changed[=REF]` in journey arguments into the cases the touched files reach.

A touched journey module selects every case whose implementation imports it, directly or
through other journey modules; a touched module of the harness core (host, suite, session
setup, the case table) selects every case. Any other path goes through the path map in
`journey_paths.py`. Explicit case names on the same command line stay selected. Imports are
read statically: journey modules have import-time side effects.

Prints the expanded argument list, one per line; `--none` when nothing is affected.
"""

import ast
import json
import os
import subprocess
import sys
from pathlib import Path

JOURNEY = Path(__file__).resolve().parent
REPO = JOURNEY.parents[1]
SEARCH = (JOURNEY, REPO / "scripts/fixtures", REPO / "scripts/lib")
INERT_TOP = {"docs", ".agents", ".claude"}
# Entry points every run goes through; the case table's own module counts as core too.
CORE = ("host", "suite", "desktop")
REGISTRIES = ("desktop", "hdr_registry", "window_registry")


def touched(ref):
    """Paths changed since the merge base with `ref`, staged, unstaged or untracked."""
    git = ["git", "-C", str(REPO)]
    base = subprocess.check_output([*git, "merge-base", ref, "HEAD"], text=True).strip()
    tracked = subprocess.check_output([*git, "diff", "--name-only", base], text=True)
    untracked = subprocess.check_output(
        [*git, "ls-files", "--others", "--exclude-standard"], text=True
    )

    return set((tracked + untracked).split())


def locate(name):
    return next((d / f"{name}.py" for d in SEARCH if (d / f"{name}.py").exists()), None)


def tree(name):
    return ast.parse(locate(name).read_text())


def imports(name):
    """Local module names one module imports."""
    for node in ast.walk(tree(name)):
        if isinstance(node, ast.Import):
            names = [alias.name for alias in node.names]
        elif isinstance(node, ast.ImportFrom) and node.module and not node.level:
            names = [node.module]
        else:
            continue

        yield from (n for n in names if locate(n))


def closure(roots, stop=()):
    seen = set()
    pending = list(roots)

    while pending:
        if (name := pending.pop()) in seen:
            continue

        seen.add(name)

        if name not in stop:
            pending.extend(imports(name))

    return seen


def case_roots():
    """Case name -> modules its implementation lives in, read from the case tables."""
    functions = {
        node.name: node for node in tree("desktop").body if isinstance(node, ast.FunctionDef)
    }
    local = bound_modules("desktop")
    roots = {}

    for registry in REGISTRIES:
        for node in ast.walk(tree(registry)):
            if not isinstance(node, ast.Dict):
                continue

            for key, value in zip(node.keys, node.values, strict=True):
                if not isinstance(key, ast.Constant):
                    continue

                if isinstance(value, ast.Attribute) and isinstance(value.value, ast.Name):
                    roots[key.value] = {bound_modules(registry)[value.value.id]}
                elif isinstance(value, ast.Name) and value.id in functions:
                    body = ast.walk(functions[value.id])
                    roots[key.value] = {
                        local[n.id] for n in body if isinstance(n, ast.Name) and n.id in local
                    }

    return roots


def bound_modules(name):
    """Global name -> local module it came from, for `import x as y` and `from x import f`."""
    bound = {}

    for node in tree(name).body:
        if isinstance(node, ast.Import):
            for alias in node.names:
                bound[alias.asname or alias.name] = alias.name
        elif isinstance(node, ast.ImportFrom) and node.module and not node.level:
            for alias in node.names:
                bound[alias.asname or alias.name] = node.module

    return {key: module for key, module in bound.items() if locate(module)}


def core_modules():
    """Runner core: the entry points, what they import directly and the shared helpers beyond.

    A case module the entry points only reach through another case module selects its own
    cases (by_case); a direct import of the entry points can be session setup, so it runs all.
    """
    owned = set().union(*case_roots().values())
    direct = set(CORE) | {name for module in ("host", "suite") for name in imports(module)}

    return closure(direct, stop=owned | {"desktop"}) - (owned - direct)


def select(paths, cases):
    core = core_modules()
    by_case = {name: closure(roots, stop={"desktop"}) for name, roots in case_roots().items()}
    selected = set()

    for path in paths:
        parts = Path(path).parts

        if not parts or parts[0] in INERT_TOP or path.endswith(".md"):
            continue

        absolute = (REPO / path).resolve()

        if absolute.suffix != ".py" or absolute.parent not in SEARCH:
            return list(cases), f"{path} is product or build input"

        if absolute.stem in core:
            return list(cases), f"{path} is harness core"

        selected.update(name for name, files in by_case.items() if absolute.stem in files)

    return [name for name in cases if name in selected], None


def case_names():
    return list(case_roots())


def listing(cases):
    """Case names with the last passing wall seconds per renderer, slowest first."""
    target = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / ".target")
    target = target / "flow/journey-durations.json"

    try:
        seconds = json.loads(target.read_text())
    except (OSError, ValueError):
        seconds = {}

    def measured(case, renderer):
        return seconds.get(f"{renderer} {case}")

    rows = [(case, measured(case, "software"), measured(case, "vulkan")) for case in cases]
    rows.sort(key=lambda row: -((row[1] or 0) + (row[2] or 0)))

    for case, software, vulkan in rows:
        cells = (f"{value:6.1f}" if value is not None else "     -" for value in (software, vulkan))
        print(f"{case:32} {' '.join(cells)}", file=sys.stderr)


def expand(argv):
    flags = [arg for arg in argv if arg == "--changed" or arg.startswith("--changed=")]

    if "--list" in argv:
        rest = [arg for arg in argv if arg != "--list"]
        expanded = expand(rest) if flags else rest
        named = [arg for arg in expanded if not arg.startswith("-")]
        print(f"{'case':32} {'soft s':>6} {'vulk s':>6}", file=sys.stderr)
        listing(named or (case_names() if expanded != ["--none"] else []))

        return ["--done"]

    if not flags:
        return argv

    ref = flags[-1].partition("=")[2] or "origin/main"
    rest = [arg for arg in argv if arg not in flags]
    import journey_paths

    chosen, reason = journey_paths.select(touched(ref), case_names())
    full = chosen is None
    chosen = case_names() if full else chosen
    # Option values stay beside their options: new cases only append.
    added = [case for case in chosen if case not in rest]
    note = f"full suite: {reason}" if full else f"{reason} since {ref}"
    print(f"journey --changed: {note}", file=sys.stderr)

    if not chosen and not any(arg in case_names() for arg in rest):
        return ["--none"]

    return [*rest, *added]


if __name__ == "__main__":
    print("\n".join(expand(sys.argv[1:])))
