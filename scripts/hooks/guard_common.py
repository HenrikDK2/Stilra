"""Shared helpers for the Bash PreToolUse guards (token-guard.py, guard_git.py)."""

import os
import pathlib
import re
import subprocess
import sys

OUTPUT_BYTES = 8 * 1024
OUTPUT_LINES = 200
MEASURE_SECONDS = 4

# A command that ends in a redirect or a filtering consumer prints (almost) nothing.
FILTERS = r"(?:head|tail|rg|grep|wc|jq|python3?|awk|sed|cut|uniq|tr|xargs|column|fold)\b"
OUTPUT_SINK = re.compile(rf"\s*(?:\|\s*{FILTERS}|(?:[12]?>)?>(?!&))")


def block(reason: str) -> None:
    print(f"Blocked: {reason}.", file=sys.stderr)
    sys.exit(2)


def measured_output(argv: list[str], cwd: pathlib.Path) -> tuple[int, int, bool] | None:
    """Run a read-only listing and return (bytes, lines, truncated) of its stdout.

    Reads at most OUTPUT_BYTES + 1 bytes, then stops the process. Returns None when the
    command cannot be measured (missing binary, timeout), so the caller falls back to
    its static estimate.
    """
    env = {**os.environ, "GIT_PAGER": "cat", "PAGER": "cat", "GIT_OPTIONAL_LOCKS": "0"}

    try:
        process = subprocess.Popen(
            argv,
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
    except OSError:
        return None

    try:
        data = process.stdout.read(OUTPUT_BYTES + 1)
    except OSError:
        return None
    finally:
        process.kill()
        process.wait()

    return len(data), data.count(b"\n"), len(data) > OUTPUT_BYTES


def small_enough(measure: tuple[int, int, bool] | None) -> bool:
    """True when a measurement shows the whole output fits the budget."""
    if measure is None:
        return False

    size, lines, truncated = measure

    return not truncated and size <= OUTPUT_BYTES and lines <= OUTPUT_LINES


def briefed(cwd: pathlib.Path) -> bool:
    """True inside a briefed worker checkout (`.target/worker/brief` at the repo root)."""
    top = subprocess.run(
        ["git", "-C", str(cwd), "rev-parse", "--show-toplevel"], capture_output=True, text=True
    ).stdout.strip()

    return bool(top) and (pathlib.Path(top) / ".target/worker/brief").is_file()
