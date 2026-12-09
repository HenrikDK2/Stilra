"""Crates affected by this branch, with the workspace fallback rules of lint_rust.

`affected_set()` returns None for the whole workspace (global files, unowned Rust, no main
ref, or nothing changed, which is main itself) or the set of affected package names.
"""

import contextlib
from importlib import import_module
import io
from pathlib import Path
import os
import subprocess

from lint_cache import LintCache
from lint_rust import affected_crates, crate_directories


def git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def branch_changes():
    """Paths changed since the merge base with main, plus the working tree. None: unknown."""
    for ref in ("main", "origin/main"):
        base = git("merge-base", ref, "HEAD")

        if base.returncode:
            continue

        tracked = subprocess.check_output(
            [
                "git",
                "diff",
                "--no-ext-diff",
                "--no-renames",
                "--name-only",
                "-z",
                base.stdout.strip(),
            ]
        )
        untracked = subprocess.check_output(["git", "ls-files", "-z", "-o", "--exclude-standard"])
        paths = {Path(os.fsdecode(p)) for p in (tracked + untracked).split(b"\0") if p}

        return paths or None

    return None


def affected_set(metadata=None, changes=None):
    changes = branch_changes() if changes is None else changes

    if changes is None:
        return None

    if metadata is None:
        metadata = import_module("check-deps").metadata()

    cache = LintCache()

    try:
        with contextlib.redirect_stdout(io.StringIO()):
            references = import_module("check-crates").check(cache, metadata)
    except SystemExit:
        return None
    finally:
        cache.flush()

    return affected_crates(changes, crate_directories(metadata), references)
