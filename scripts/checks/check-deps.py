#!/usr/bin/env python3
"""Fail if a workspace crate depends directly on a non-allowed crate.

Policy (docs/decisions/0001-dependency-policy.md): direct dependencies are
workspace crates or wayland-rs crates (name starts with "wayland-").
"""

import argparse
import json
import subprocess
import sys


def metadata():
    return json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"]
        )
    )


def violations(meta):
    members = {package["name"] for package in meta["packages"]}

    return [
        f"{package['name']} -> {dependency['name']}"
        for package in meta["packages"]
        for dependency in package["dependencies"]
        if dependency["name"] not in members and not dependency["name"].startswith("wayland-")
    ]


def check(meta, cache):
    bad, save = cache.get("dependency-policy", [cache.version("check-deps.py"), meta])

    if bad is None:
        bad = violations(meta)

    save(bad)

    if bad:
        sys.exit("disallowed direct dependencies:\n  " + "\n  ".join(bad))

    print(f"dependency policy ok ({len(meta['packages'])} workspace crates)")


if __name__ == "__main__":
    from importlib import import_module

    from lint_cache import LintCache

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--crate-graph", action="store_true", help="also check component boundaries"
    )
    args = parser.parse_args()
    meta = metadata()
    cache = LintCache()
    check(meta, cache)

    if args.crate_graph:
        import_module("check-crates").check(cache, meta)

    cache.flush()
