"""Compatibility shim over `stilra-dev scope`: branch changes and the crates they affect.

`affected_set()` returns None for the whole workspace or unknown scope, else a set of crate names.
Used by scripts/dev until part B moves it into the binary.
"""

from pathlib import Path
import os
import subprocess

COMMAND = ["cargo", "run", "-q", "--locked", "-p", "stilra-dev", "--", "scope"]


def _scope(what):
    done = subprocess.run([*COMMAND, what], capture_output=True, check=False)

    if done.returncode == 3:
        return None

    if done.returncode:
        raise subprocess.CalledProcessError(done.returncode, COMMAND, done.stdout, done.stderr)

    return done.stdout


def branch_changes():
    """Paths changed since the merge base with main, plus the working tree. None: unknown."""
    out = _scope("changes")

    return None if out is None else {Path(os.fsdecode(p)) for p in out.split(b"\0") if p} or None


def affected_set(metadata=None, changes=None):
    out = _scope("affected")

    return None if out is None else set(out.decode().split())
