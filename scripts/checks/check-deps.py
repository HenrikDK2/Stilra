#!/usr/bin/env python3
"""Fail if a workspace crate depends directly on a non-allowed crate.

Dependency policy: direct dependencies are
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


# owner 2026-12-09: K3 gcr secret-exchange only. Exact-pinned RustCrypto crates, used
# solely by the keyring prompter in stilra-polkit; no other crate may depend on them.
EXCEPTIONS = {
    "stilra-polkit": {"aes", "cbc", "crypto-bigint", "hkdf", "sha2", "zeroize"},
}


def allowed(package, dependency, members):
    name = dependency["name"]

    return (
        name in members
        or name.startswith("wayland-")
        or (
            name in EXCEPTIONS.get(package["name"], ())
            and dependency["req"].startswith("=")
            and not dependency["uses_default_features"]
        )
    )


def violations(meta):
    members = {package["name"] for package in meta["packages"]}

    return [
        f"{package['name']} -> {dependency['name']}"
        for package in meta["packages"]
        for dependency in package["dependencies"]
        if not allowed(package, dependency, members)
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
