#!/usr/bin/env python3
"""Fail if the crate graph breaks the modular component rule.

Layout: crates/<group>/<part>. `shared` is the shared group; every other group
is a component. `wm-sys` (shared/sys) counts as shared.

Rules (AGENTS.md "Modular"):
- A component crate depends on crates of its own group, shared crates and wm-sys.
- A shared crate depends on shared crates and wm-sys only.
- Dev-dependencies follow the same rules unless listed in TEST_ONLY.
- File includes (`include_str!`, `#[path]`) must not reach into another component.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

SHARED = "shared"
SYS_CRATE = "wm-sys"

# Dev-dependency edges allowed for tests only: (crate, dependency) -> reason.
TEST_ONLY = {}

INCLUDE = re.compile(
    r'(?:include_str|include_bytes|include)!\(\s*"([^"]+)"'
    r'|#\[path\s*=\s*"([^"]+)"\]'
)

root = Path(__file__).resolve().parent.parent
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=root
    )
)
packages = {p["name"]: p for p in meta["packages"]}


def group_of(path):
    relative = Path(path).resolve().relative_to(root / "crates")
    return relative.parts[0]


groups = {name: group_of(p["manifest_path"]) for name, p in packages.items()}


def allowed(owner, dependency):
    if dependency == SYS_CRATE or groups[dependency] == SHARED:
        return True

    return groups[owner] != SHARED and groups[owner] == groups[dependency]


problems = []
used_exceptions = set()

for name, package in packages.items():
    for dep in package["dependencies"]:
        target = dep["name"]

        if target not in packages or allowed(name, target):
            continue

        edge = (name, target)
        kind = dep["kind"] or "normal"

        if kind == "dev" and edge in TEST_ONLY:
            used_exceptions.add(edge)
            print(f"test-only exception: {name} -> {target}: {TEST_ONLY[edge]}")
            continue

        owner_kind = "shared crate" if groups[name] == SHARED else f"component {groups[name]}"
        problems.append(f"{name} ({owner_kind}) -> {target} ({groups[target]}) [{kind}]")

for edge in sorted(set(TEST_ONLY) - used_exceptions):
    problems.append(f"stale TEST_ONLY entry: {edge[0]} -> {edge[1]}")

for name, package in packages.items():
    crate_dir = Path(package["manifest_path"]).parent

    for source in crate_dir.rglob("*.rs"):
        for match in INCLUDE.finditer(source.read_text()):
            target = (source.parent / (match.group(1) or match.group(2))).resolve()

            try:
                other = group_of(target)
            except ValueError:
                continue

            if other != groups[name] and not (other == SHARED and groups[name] != SHARED):
                problems.append(f"{source.relative_to(root)} includes {target.relative_to(root)}")

if problems:
    sys.exit("crate graph violations:\n  " + "\n  ".join(problems))

print(f"crate graph ok ({len(packages)} workspace crates)")
