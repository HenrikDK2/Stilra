#!/usr/bin/env python3
"""Fail if a workspace crate depends directly on a non-allowed crate.

Every locked third-party crate needs an entry in scripts/checks/dependency-register.toml.
Dependency policy: direct dependencies are
workspace crates or wayland-rs crates (name starts with "wayland-").
"""

import argparse
import json
import subprocess
import sys
import tomllib
from pathlib import Path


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
    # Test fake only, never in product: the sx-aes-1 caller half of the keyring-prompt journey.
    "stilra-fakes": {"aes", "cbc", "crypto-bigint", "hkdf", "sha2"},
    # lead 2026-12-10 (S9, owner rule: third-party allowed where own code is not faster):
    # libraries that replace own decoders and shaping after a parity and speed proof.
    # An entry whose library is not kept is removed when S9B lands.
    "stilra-image": {"image-webp", "png", "zune-jpeg"},
    "stilra-font": {"harfrust"},
}
# Crates only tests may link: a normal (non-dev) dependency on one is a violation, except
# between test-only crates (the tier-2 harness binary runs the fakes).
TEST_ONLY = {"stilra-fakes", "stilra-journey-boot"}


def allowed(package, dependency, members):
    name = dependency["name"]

    if name in TEST_ONLY and dependency.get("kind") != "dev" and package["name"] not in TEST_ONLY:
        return False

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


REGISTER = Path("scripts/checks/dependency-register.toml")
LOCK = Path("Cargo.lock")
DEPENDENCY_VERDICTS = {"keep", "replace-with-own"}
OWN_VERDICTS = {"keep-own", "replace-candidate", "replaced", "undecided"}
DEPENDENCY_FIELDS = ("reason", "use")
OWN_FIELDS = ("reason", "crate", "candidate", "measured")


def entry_problems(kind, entries, key, verdicts, required):
    problems = []
    seen = set()

    for entry in entries:
        name = entry.get(key, "?")

        if name in seen:
            problems.append(f"register: duplicate {kind} {name}")

        seen.add(name)
        problems += [
            f"register: {kind} {name} lacks {field}" for field in required if not entry.get(field)
        ]

        if entry.get("verdict") not in verdicts:
            problems.append(f"register: {kind} {name} verdict must be one of {sorted(verdicts)}")

    return problems


def register_violations(register, lock, members):
    """Third-party crates in the lock without an entry, stale entries, incomplete entries."""
    locked = {package["name"] for package in lock["package"] if "source" in package}
    entries = register.get("dependency", [])
    own = register.get("own", [])
    named = {entry.get("name") for entry in entries}
    problems = [
        f"{name}: locked third-party crate missing from the register"
        for name in sorted(locked - named)
    ]
    problems += [
        f"{name}: register entry for a crate that is not locked" for name in sorted(named - locked)
    ]
    problems += entry_problems(
        "dependency", entries, "name", DEPENDENCY_VERDICTS, DEPENDENCY_FIELDS
    )
    problems += entry_problems("own area", own, "area", OWN_VERDICTS, OWN_FIELDS)
    problems += [
        f"register: own area {entry['area']} names unknown crate {entry['crate']}"
        for entry in own
        if entry.get("crate") not in members
    ]

    return problems


def register_state():
    return REGISTER.read_text(), LOCK.read_text()


def check_register(meta, cache):
    state = register_state()
    key = [cache.version("check-deps.py"), [package["name"] for package in meta["packages"]], state]
    bad, save = cache.get("dependency-register", key)

    if bad is None:
        members = {package["name"] for package in meta["packages"]}
        bad = register_violations(tomllib.loads(state[0]), tomllib.loads(state[1]), members)

    save(bad)

    if bad:
        sys.exit("dependency register:\n  " + "\n  ".join(bad))

    print(f"dependency register ok ({REGISTER})")


def check(meta, cache):
    bad, save = cache.get("dependency-policy", [cache.version("check-deps.py"), meta])

    if bad is None:
        bad = violations(meta)

    save(bad)

    if bad:
        sys.exit("disallowed direct dependencies:\n  " + "\n  ".join(bad))

    print(f"dependency policy ok ({len(meta['packages'])} workspace crates)")
    check_register(meta, cache)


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
        import devtool

        devtool.run("check-crates")

    cache.flush()
