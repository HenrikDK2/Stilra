#!/usr/bin/env python3
"""Fail when a test switch can reach a shipped binary.

Test switches (WM_TEST_* and the other test-only environment overrides, the virtual clock,
the test-control global) exist only in builds with stilra-sys feature `test-switches`
(libs/platform/sys/src/test_switch.rs). Two scans:

    check-test-switches.py                  source: every switch literal in shipped crate
                                            sources sits inside test_var!/test_string!/
                                            fixture_var! or a feature-gated module (lint)
    check-test-switches.py --release        build the nix-shipped crates (`cargo build
                                            --release -p ...` from nix/packages.nix, no
                                            features) into .target/rel and scan their binaries
    check-test-switches.py --binaries F...  scan existing binaries
    check-test-switches.py --self-test      prove both scans fail on a planted violation

Switch names come from the sources themselves: every literal passed to the macros, plus any
WM_TEST_* string, STILRA_VCLOCK and STILRA_TEST_CONTROL_SECRET.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCOPE = ["packages/**/*.rs", "libs/**/*.rs"]
# Harness crates, tests and benches never ship; gated modules compile only with the feature.
EXCLUDED = [
    ":!**/tests/**",
    ":!**/examples/**",
    ":!**/benches/**",
    ":!libs/support/**",
    ":!packages/wm/wm-bench/**",
]
GATED = (
    "libs/platform/sys/src/vclock.rs",
    "libs/platform/sys/src/vclock/",
    "packages/wm/wm/src/testing/",
    "packages/wm/wm/src/handlers/test_control",
)
MACRO = re.compile(r'(?:test_var|test_string|fixture_var)!\(\s*"([A-Z][A-Z0-9_]*)"')
ALWAYS = re.compile(r"WM_TEST_[A-Z0-9_]+|STILRA_VCLOCK|STILRA_TEST_CONTROL_SECRET")
LITERAL = re.compile(r'"([A-Z][A-Z0-9_]*)"')
TARGET = ROOT / ".target/rel"


def git_sources():
    result = subprocess.run(
        ["git", "grep", "-l", "", "--", *SCOPE, *EXCLUDED],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )

    return [ROOT / name for name in result.stdout.split()]


def switch_names(sources):
    """Names passed to the switch macros anywhere in the workspace."""
    names = set()

    for path in sources:
        # Generic names (`USER` as a fixture fallback) are not switch-specific: skip them.
        names.update(n for n in MACRO.findall(path.read_text(errors="replace")) if "_" in n)

    return names


def source_problems(sources, names):
    """Switch literals outside the macros and the gated modules."""
    issues = []

    for path in sources:
        relative = path.relative_to(ROOT).as_posix() if path.is_relative_to(ROOT) else str(path)

        if relative.startswith(GATED):
            continue

        for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
            if line.lstrip().startswith("//"):
                continue

            for match in LITERAL.finditer(line):
                name = match[1]
                inside = re.search(
                    r"(?:test_var|test_string|fixture_var)!\(\s*$", line[: match.start()]
                )

                if (name in names or ALWAYS.fullmatch(name)) and not inside:
                    issues.append(
                        f"{relative}:{number}: switch {name} outside stilra_sys::test_var!/"
                        "test_string!/fixture_var! (it would ship in release binaries)"
                    )

    return issues


def known_prefix(match, names):
    """Unterminated rodata runs `WM_TEST_A` into its neighbour: report the known name."""
    prefixes = [name for name in names if match.startswith(name)]

    return max(prefixes, key=len) if prefixes else match


def binary_problems(binaries, names):
    """Switch names present in `binaries` (any byte context, like `strings | grep`)."""
    pattern = re.compile(
        rb"|".join(
            [re.escape(n).encode() for n in sorted(names, key=len, reverse=True)]
            + [ALWAYS.pattern.encode()]
        )
    )
    issues = []

    for binary in binaries:
        data = Path(binary).read_bytes()
        found = sorted({known_prefix(match.decode(), names) for match in pattern.findall(data)})

        if found:
            issues.append(f"{binary}: test switches {', '.join(found)}")

    return issues


def shipped_crates():
    text = (ROOT / "nix/packages.nix").read_text()

    return sorted(
        {
            c
            for group in re.findall(r"crates = \[([^\]]*)\]", text)
            for c in re.findall(r'"([^"]+)"', group)
        }
    )


def release_binaries(crates):
    """Build `crates` like nix does (release, no features) and return their binaries."""
    arguments = [arg for crate in crates for arg in ("-p", crate)]
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET), "STILRA_BUILD_COMMIT": "check"}
    subprocess.run(
        ["cargo", "build", "--quiet", "--release", "--locked", *arguments],
        cwd=ROOT,
        env=env,
        check=True,
    )
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=ROOT
        )
    )
    bins = [
        target["name"]
        for package in metadata["packages"]
        if package["name"] in crates
        for target in package["targets"]
        if "bin" in target["kind"]
    ]

    return [TARGET / "release" / name for name in bins]


def self_test(names):
    """A planted switch must fail both scans; clean inputs must pass."""
    with tempfile.TemporaryDirectory() as directory:
        planted = Path(directory) / "planted.rs"
        planted.write_text('fn f() { let _ = std::env::var_os("WM_TEST_PLANTED"); }\n')
        clean = Path(directory) / "clean.rs"
        clean.write_text('fn f() { let _ = stilra_sys::test_var!("WM_TEST_PLANTED"); }\n')
        binary = Path(directory) / "planted.bin"
        binary.write_bytes(b"\x7fELF\0\0WM_TEST_PLANTED\0" + b"STILRA_LOG\0")
        clean_binary = Path(directory) / "clean.bin"
        clean_binary.write_bytes(b"\x7fELF\0\0STILRA_LOG\0STILRA_PROFILE\0")
        checks = [
            ("planted source fails", bool(source_problems([planted], names))),
            ("macro source passes", not source_problems([clean], names)),
            ("planted binary fails", bool(binary_problems([binary], names))),
            ("clean binary passes", not binary_problems([clean_binary], names)),
        ]

    for label, passed in checks:
        print(f"{'ok' if passed else 'FAILED'}: {label}")

    return 0 if all(passed for _, passed in checks) else 1


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    sources = git_sources()
    names = switch_names(sources + list((ROOT / "libs/support").rglob("*.rs")))

    if argv[:1] == ["--self-test"]:
        return self_test(names)

    if argv[:1] == ["--release"]:
        binaries = release_binaries(shipped_crates())
        issues = binary_problems(binaries, names)
        print(f"scanned {len(binaries)} release binaries for {len(names)} switch names")
    elif argv[:1] == ["--binaries"]:
        issues = binary_problems(argv[1:], names)
    else:
        issues = source_problems(sources, names)

    for issue in issues:
        print(issue)

    return 1 if issues else 0


if __name__ == "__main__":
    sys.exit(main())
