#!/usr/bin/env python3
"""One loop command: build + affected tests (Rust journey cases included) for the current diff.

    scripts/dev/verdict.py        (or `just verdict`)

Prints exactly five lines (verdict, what ran, counts, first failure file:line, log path);
the full log is `.target/logs/verdict.log`; the exit code is the verdict. Docs-only diffs run
the doc checks; anything else runs `test-crates.py --changed`, which builds and tests every
affected crate. Journey cases are cargo tests (`stilra-journey` plus
`<package>/tests/journey_*.rs`), so they run with their crate and a change to the harness
crate selects its dependents. Nothing here touches the Python journey suite; `just gate`
still owns lint and the full gate.
"""

import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(os.environ.get("VERDICT_ROOT") or Path(__file__).resolve().parents[2])
sys.path.insert(0, str(ROOT / "scripts/checks"))

LOG = Path(os.environ.get("CARGO_TARGET_DIR") or ".target") / "logs/verdict.log"
RESULT = re.compile(r"(\d+) tests? run: (\d+) passed")
PANIC = re.compile(r"panicked at (\S+?:\d+)")
COMPILE = re.compile(r"^\s*--> (\S+?:\d+)")
FAIL = re.compile(r"^\s*(?:FAIL|SIGABRT|TIMEOUT)\s+\[[^\]]*\]\s+(.*\S)")


def run(command):
    """Run into the log. Return (exit code, log text)."""
    LOG.parent.mkdir(parents=True, exist_ok=True)

    with LOG.open("wb") as out:
        code = subprocess.run(
            command, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=out, stderr=out
        ).returncode

    text = LOG.read_text(errors="replace")

    # `scripts/dev/run` keeps the full output in its own log and prints only a digest.
    for name in re.findall(r"^log (\S+)$", text, re.M):
        if (full := ROOT / name).is_file():
            text += full.read_text(errors="replace")

    return code, text


def plan():
    """(label, command or None) for the current diff."""
    from scope import branch_changes

    changes = branch_changes()
    tests = ["python3", "scripts/dev/test-crates.py", "--no-doc"]

    if changes is None:
        dirty = subprocess.run(
            ["git", "status", "--porcelain"], capture_output=True, text=True, cwd=ROOT
        ).stdout.strip()
        differs = subprocess.run(["git", "diff", "--quiet", "main"], cwd=ROOT).returncode

        if not dirty and not differs:
            return "nothing (no diff against main)", None

        return "build+tests --workspace (diff unknown)", tests

    if all(path.suffix == ".md" for path in changes):
        return f"check-docs ({len(changes)} md)", ["python3", "scripts/checks/lint.py", "docs"]

    return "build+tests --changed", [*tests, "--changed"]


def counts(text, code):
    lines = [line for line in text.splitlines() if RESULT.search(line)]

    if not lines:
        return "counts: n/a" if code == 0 else "counts: none (build or setup failure)"

    line = lines[-1]
    ran = RESULT.search(line).group(1)
    nums = {word: int(n) for n, word in re.findall(r"(\d+) (passed|failed|skipped)", line)}

    return (
        f"counts: {ran} run, {nums.get('passed', 0)} passed, "
        f"{nums.get('failed', 0)} failed, {nums.get('skipped', 0)} skipped"
    )


def first_failure(text, code):
    """file:line and test name of the first failure, from the log."""
    if code == 0:
        return "first failure: none"

    lines = text.splitlines()
    name = next((m.group(1) for line in lines if (m := FAIL.match(line))), "")
    where = next((m.group(1) for line in lines if (m := PANIC.search(line))), "")
    where = where or next((m.group(1) for line in lines if (m := COMPILE.match(line))), "")

    if where or name:
        return f"first failure: {where or '?'} {name}".rstrip()[:160]

    tail = next((line.strip() for line in reversed(lines) if line.strip()), "no output")

    return f"first failure: {tail[:140]}"


def main():
    start = time.monotonic()
    label, command = plan()
    code, text = run(command) if command else (0, "")
    verdict = "ok" if code == 0 else f"FAILED (exit {code})"
    print(
        "\n".join(
            [
                f"verdict: {verdict} in {time.monotonic() - start:.1f} s",
                f"ran: {label}",
                counts(text, code) if command else "counts: 0 run",
                first_failure(text, code),
                f"log: {LOG}",
            ]
        )
    )

    return code


if __name__ == "__main__":
    sys.exit(main())
