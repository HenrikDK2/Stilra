#!/usr/bin/env python3
"""Fail when a session-crate source reads real time outside the allowlist.

Journeys on the virtual clock (scripts/journey/vclock.py) advance only time read through
stilra-sys monotonic_ns and Timer. `Instant::now` or `thread::sleep` in code that runs in a
journey session keeps real time and stalls or races a skip, so new callers must use the
stilra-sys clock or be listed in scripts/checks/vclock-time-allowlist. Listed files that no
longer match must leave the list.
"""

import re
import subprocess
import sys
from pathlib import Path

ALLOWLIST = Path("scripts/checks/vclock-time-allowlist")
PATTERN = r"Instant::now|thread::sleep"
SCOPE = ["packages/**/*.rs", "libs/**/*.rs"]
EXCLUDED = [":!**/tests/**", ":!**/benches/**", ":!**/examples/**", ":!**/*test*.rs"]


def callers():
    result = subprocess.run(
        ["git", "grep", "-lE", PATTERN, "--", *SCOPE, *EXCLUDED],
        capture_output=True,
        text=True,
        check=False,
    )

    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.strip())

    return set(result.stdout.split())


def allowed():
    lines = ALLOWLIST.read_text().splitlines()

    return {line.strip() for line in lines if line.strip() and not line.startswith("#")}


def problems(found, listed):
    unlisted = [
        f"{path}: reads real time ({PATTERN}); use stilra-sys monotonic_ns/Timer"
        for path in sorted(found - listed)
    ]
    stale = [
        f"{path}: no longer reads real time; remove it from {ALLOWLIST}"
        for path in sorted(listed - found)
    ]

    return unlisted + stale


def main():
    issues = problems(callers(), allowed())

    for issue in issues:
        print(issue)

    return 1 if issues else 0


if __name__ == "__main__":
    sys.exit(main())
