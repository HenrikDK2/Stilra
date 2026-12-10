"""Workspace crate graph for journey selection, read from the Cargo manifests (no cargo run).

`load()` returns {package: Package(name, dir, deps, bins)}; `deps` are normal and build
dependencies on other workspace packages (dev-dependencies never reach a running desktop).
`reverse(graph, names)` is `names` plus every package that depends on them, transitively.
Parsing about 60 manifests takes ~30 ms; `scripts/dev/test_journey_select.py` checks the graph
against `cargo metadata` when cargo is on PATH.
"""

import tomllib
from dataclasses import dataclass, field
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SKIP = {".git", ".target", "target", "node_modules", "result"}


@dataclass
class Package:
    name: str
    dir: str
    deps: set = field(default_factory=set)
    bins: list = field(default_factory=list)


def manifests(root):
    found = []
    stack = [root]

    while stack:
        for entry in stack.pop().iterdir():
            if entry.is_dir() and entry.name not in SKIP and not entry.name.startswith("."):
                stack.append(entry)
            elif entry.name == "Cargo.toml":
                found.append(entry)

    return sorted(found)


def binaries(directory, data):
    names = [item["name"] for item in data.get("bin", []) if "name" in item]

    explicit_main = any(item.get("path") == "src/main.rs" for item in data.get("bin", []))

    if (directory / "src/main.rs").exists() and not explicit_main:
        names.append(data["package"]["name"])

    bin_dir = directory / "src/bin"

    if bin_dir.is_dir():
        names += [p.stem if p.is_file() else p.name for p in bin_dir.iterdir()]

    return sorted(set(names))


def load(root=REPO):
    packages = {}

    for path in manifests(root):
        data = tomllib.loads(path.read_text())

        if "package" not in data:
            continue

        package = Package(data["package"]["name"], str(path.parent.relative_to(root)))
        package.bins = binaries(path.parent, data)
        package.deps = {
            name for table in ("dependencies", "build-dependencies") for name in data.get(table, {})
        }
        packages[package.name] = package

    for package in packages.values():
        package.deps &= packages.keys()

    return packages


def reverse(graph, names):
    closure = set(names)
    grown = True

    while grown:
        grown = False

        for package in graph.values():
            if package.name not in closure and package.deps & closure:
                closure.add(package.name)
                grown = True

    return closure


def owner(graph, path):
    """The package whose directory holds `path` (longest directory wins), or None."""
    best = None

    for package in graph.values():
        inside = path == package.dir or path.startswith(package.dir + "/")

        if inside and (best is None or len(package.dir) > len(best.dir)):
            best = package

    return best
