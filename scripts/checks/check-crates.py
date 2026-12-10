#!/usr/bin/env python3
"""Fail if the crate graph breaks the modular component rule.

Layout: packages/<component>/<crate> and libs/<layer>/<crate>. Each component owns its
crates. All libraries share one owner.

Rules (AGENTS.md "Modular"):
- A component crate depends on crates of its own group and libs crates.
- A libs crate depends on libs crates of its own layer or a lower one. Layer order, lowest
  first: platform < support < protocol < toolkit < services < facade (packages count as facade).
- Inside a component, crates listed in COMPONENT_TIERS depend only on lower tiers.
- Dev-dependencies follow the same rules unless listed in TEST_ONLY.
- File includes (`include_str!`, `#[path]`) must not reach into another component.
- Only the low-level crates in UNSAFE_CRATES may opt out of the workspace `unsafe_code` lint;
  other files need an UNSAFE_FILES entry with a reason.
- Among UNSAFE_CRATES only the SYS_EDGES edges exist: core and pixels are leaves, the others
  build on core alone, so a crate that needs one of them never compiles the rest.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

LIBS = "libs"
LAYERS = ["platform", "support", "protocol", "toolkit", "services", "facade"]
COMPONENTS = {
    "file-manager",
    "greeter",
    "image-viewer",
    "launcher",
    "lock-screen",
    "on-screen-display",
    "notifications",
    "panel",
    "polkit-auth",
    "screenshot",
    "wm",
}

# Crates split out of a component, lowest tier first. A listed crate depends only on listed
# crates of a lower tier in its component; unlisted crates of the component (the composition
# root and tools) sit on top. Keeps extracted compositor crates from reaching back into `wm`.
COMPONENT_TIERS = {
    "wm": ["wm-core", "wm-output", "wm-effects", "wm-profile-probe", "wm-input", "wm-xwayland"],
}

# Dev-dependency edges allowed for tests only: (crate, dependency) -> reason. They may break
# the layer order and the libs-only rule.
TEST_ONLY = {
    ("stilra-keymap", "stilra-test"): "robustness tests use the shared allocation probe",
}
# Normal edges of test-harness libs crates: (crate, dependency) -> reason. Allowed only while
# every dependent takes the harness as a dev-dependency, so no product build links through it.
HARNESS = {
    ("stilra-fakes", "stilra-dbus"): "fake bus services speak the real D-Bus wire code",
    ("stilra-fakes", "stilra-wlclient"): "fake compositor clients use the real client helpers",
    ("stilra-journey", "stilra-dbus"): "journey harness inspects the fake session bus",
    ("stilra-journey", "stilra-image"): "journey harness decodes captured frames",
    ("stilra-journey", "wm"): "tier-1 journey harness drives the in-process compositor fixture",
    ("stilra-journey-boot", "stilra-dbus"): "boot harness starts the session bus",
}

# Low-level crates that own the safe wrappers over system interfaces (coding-guidance.md).
UNSAFE_CRATES = {
    "stilra-sys",
    "stilra-sys-display",
    "stilra-sys-pixels",
    "stilra-sys-profiling",
    "stilra-sys-vulkan",
}
# The only allowed edges between UNSAFE_CRATES: crate -> sys crates it may depend on.
SYS_EDGES = {
    "stilra-sys": set(),
    "stilra-sys-display": {"stilra-sys"},
    "stilra-sys-pixels": set(),
    "stilra-sys-profiling": {"stilra-sys"},
    "stilra-sys-vulkan": {"stilra-sys"},
}
# Files outside UNSAFE_CRATES allowed to opt out of `unsafe_code`: path -> reason.
UNSAFE_FILES = {
    "libs/support/trace/tests/session_disk.rs": "test sets the environment before threads start",
}
assert set(SYS_EDGES) == UNSAFE_CRATES
UNSAFE_OPT_OUT = re.compile(r"#!?\[(?:allow|expect)\(\s*unsafe_code\b")

INCLUDE = re.compile(
    r'(?:include_str|include_bytes|include)!\(\s*"([^"]+)"'
    r'|#\[path\s*=\s*"([^"]+)"\]'
)
# wayland-scanner macros resolve their XML against the crate manifest directory.
SCANNER = re.compile(r'generate_(?:interfaces|client_code|server_code)!\(\s*"([^"]+)"')

root = Path(__file__).resolve().parents[2]


def group_of(path):
    """The package name of a path inside packages/, or `libs`."""
    relative = Path(path).resolve().relative_to(root)

    if relative.parts[0] == LIBS:
        return LIBS

    match relative.parts:
        case ("packages", component, _, *_) if component in COMPONENTS:
            return component
        case _:
            sys.exit(f"invalid package path: {relative}")


def layer_of(path):
    """Index in LAYERS of a libs crate; packages sit in the top layer."""
    relative = Path(path).resolve().relative_to(root)

    if relative.parts[0] != LIBS:
        return len(LAYERS) - 1

    if len(relative.parts) < 3 or relative.parts[1] not in LAYERS:
        sys.exit(f"libs crate outside a known layer {LAYERS}: {relative}")

    return LAYERS.index(relative.parts[1])


def allowed(groups, layers, owner, dependency):
    if groups[dependency] == LIBS:
        return groups[owner] != LIBS or layers[dependency] <= layers[owner]

    if groups[owner] == LIBS or groups[owner] != groups[dependency]:
        return False

    tiers = COMPONENT_TIERS.get(groups[owner], [])

    if owner not in tiers:
        return True

    return dependency in tiers and tiers.index(dependency) < tiers.index(owner)


def dev_only(packages, harness):
    """True when no product build links `harness`: every dependent takes it as a
    dev-dependency, or is itself a harness crate that only dev-dependents link."""
    for name, package in packages.items():
        for dep in package["dependencies"]:
            if dep["name"] != harness or dep["kind"] == "dev":
                continue

            if not any(owner == name for owner, _ in HARNESS) or not dev_only(packages, name):
                return False

    return True


def where(groups, layers, name):
    if groups[name] == LIBS:
        return f"libs/{LAYERS[layers[name]]}"

    tiers = COMPONENT_TIERS.get(groups[name], [])
    tier = f" tier {tiers.index(name)}" if name in tiers else ""

    return f"package {groups[name]}{tier}"


def dependency_problems(packages, groups, layers):
    problems = []
    used_exceptions = set()

    for name, package in packages.items():
        for dep in package["dependencies"]:
            target = dep["name"]

            if name in UNSAFE_CRATES and target in UNSAFE_CRATES and target not in SYS_EDGES[name]:
                problems.append(f"{name} -> {target}: sys crate edge outside SYS_EDGES")

            if target not in packages or allowed(groups, layers, name, target):
                continue

            edge = (name, target)
            kind = dep["kind"] or "normal"

            if kind == "dev" and edge in TEST_ONLY:
                used_exceptions.add(edge)
                print(f"test-only exception: {name} -> {target}: {TEST_ONLY[edge]}")
                continue

            if kind == "normal" and edge in HARNESS and dev_only(packages, name):
                used_exceptions.add(edge)
                print(f"test-harness exception: {name} -> {target}: {HARNESS[edge]}")
                continue

            problems.append(
                f"{name} ({where(groups, layers, name)}) -> {target} "
                f"({where(groups, layers, target)}) [{kind}]"
            )

    for edge in sorted((set(TEST_ONLY) | set(HARNESS)) - used_exceptions):
        problems.append(f"stale TEST_ONLY/HARNESS entry: {edge[0]} -> {edge[1]}")

    return problems


def reaches_other_package(groups, owner, target):
    """True when `owner` reads a file that lives outside its package and libs/."""
    try:
        other = group_of(target)
    except ValueError:
        return False

    return other != groups[owner] and other != LIBS


def scan(packages, groups, layers, sources, probes):
    problems = dependency_problems(packages, groups, layers)
    references = {}

    for name, crate_dir, source in sources:
        text = probes.read(source)
        relative = str(source.relative_to(root))

        if (
            name not in UNSAFE_CRATES
            and relative not in UNSAFE_FILES
            and UNSAFE_OPT_OUT.search(text)
        ):
            problems.append(f"{relative}: unsafe_code outside UNSAFE_CRATES; use a sys crate")

        if re.search(r"\.symlink_metadata\(\)\s*\.is_ok\(\)", text):
            problems.append(
                f"{source.relative_to(root)}: use file_tree::entry_exists to retain lookup errors"
            )

        if source != root / "libs/platform/os/src/file_uri.rs" and re.search(
            r'(?:format!\s*\(\s*"file://\{|push_str\(\s*"file://")', text
        ):
            problems.append(f"{source.relative_to(root)}: use stilra_os::file_uri::encode(path)")

        # Includes resolve against the file, scanner macros against the crate.
        includes = [
            (source.parent, match.group(1) or match.group(2)) for match in INCLUDE.finditer(text)
        ] + [(crate_dir, match.group(1)) for match in SCANNER.finditer(text)]

        for base, reference in includes:
            target = Path(probes.record("resolve", base / reference))

            if reaches_other_package(groups, name, target):
                problems.append(f"{source.relative_to(root)} reads {target.relative_to(root)}")

            if target.is_relative_to(root):
                references.setdefault(str(target.relative_to(root)), []).append(name)

    return problems, references


def check(cache, metadata):
    packages = {package["name"]: package for package in metadata["packages"]}
    groups = {name: group_of(package["manifest_path"]) for name, package in packages.items()}
    layers = {name: layer_of(package["manifest_path"]) for name, package in packages.items()}
    sources = []

    for name, package in packages.items():
        crate_dir = Path(package["manifest_path"]).parent
        sources.extend((name, crate_dir, source) for source in sorted(crate_dir.rglob("*.rs")))

    key = [cache.version("check-crates.py"), metadata, [str(source) for _, _, source in sources]]
    problems, references = cache.graph(
        "crate-graph", key, lambda probes: scan(packages, groups, layers, sources, probes)
    )

    if problems:
        sys.exit("crate graph violations:\n  " + "\n  ".join(problems))

    print(f"crate graph ok ({len(packages)} workspace crates)")

    return references


if __name__ == "__main__":
    from lint_cache import LintCache

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--metadata-stdin", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    metadata = (
        json.load(sys.stdin)
        if args.metadata_stdin
        else json.loads(
            subprocess.check_output(
                ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=root
            )
        )
    )
    cache = LintCache()
    check(cache, metadata)
    cache.flush()
