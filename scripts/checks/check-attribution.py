#!/usr/bin/env python3
"""Reject co-author and tool attribution in branch commits and tracked files (owner rule).

Commits are checked from where HEAD left main. The commit-msg hook in
scripts/hooks/strip-attribution strips these lines automatically; this check catches commits
made without the hook.
"""

import os
from pathlib import Path
import re
import subprocess
import sys

ATTRIBUTION = re.compile(r"(?im)^\s*co-authored-by:|generated with \[?claude code\]?")
FILE_PATTERN = r"co-authored-by:|generated with \[?claude code"

# Files that must name the pattern in order to enforce it.
ALLOWED_FILES = {
    "scripts/checks/check-attribution.py",
    "scripts/hooks/commit-msg",
    "scripts/hooks/strip-attribution",
}


def git(*arguments):
    return subprocess.run(["git", *arguments], text=True, capture_output=True).stdout


def offending_commits():
    base = git("merge-base", "HEAD", "main").strip()

    if not base:
        return []

    log = git("log", "--format=%h%x00%B%x01", f"{base}..HEAD")
    found = []

    for record in log.split("\x01"):
        if "\x00" not in record:
            continue

        sha, message = record.strip("\n").split("\x00", 1)

        if ATTRIBUTION.search(message):
            found.append(sha)

    return found


def file_matches(paths):
    result = subprocess.run(
        [
            "git",
            "--literal-pathspecs",
            "grep",
            "-lz",
            "-i",
            "-E",
            FILE_PATTERN,
            "--",
            *map(str, sorted(paths)),
        ],
        stdout=subprocess.PIPE,
    )

    if result.returncode not in (0, 1):
        result.check_returncode()

    return {Path(os.fsdecode(path)): True for path in result.stdout.split(b"\0") if path}


def offending_files(cache):
    output = subprocess.check_output(["git", "ls-files", "-z", "--cached"])
    names = {os.fsdecode(name) for name in output.split(b"\0") if name} - ALLOWED_FILES
    files = sorted(
        Path(name) for name in names if Path(name).is_file() and not Path(name).is_symlink()
    )
    matches = cache.batch("attribution", files, cache.version("check-attribution.py"), file_matches)

    return [str(path) for path, match in matches.items() if match]


def main(cache):
    commits = offending_commits()
    files = offending_files(cache)

    if commits:
        print(
            f"attribution: commits {', '.join(commits)} carry Co-Authored-By or tool attribution. "
            "Remove it: git filter-branch -f --msg-filter "
            '"$PWD/scripts/hooks/strip-attribution" main..HEAD (or reword), and install '
            "the hook: cp scripts/hooks/commit-msg $(git rev-parse --git-common-dir)/hooks/"
        )

    if files:
        print(f"attribution: remove Co-Authored-By or tool attribution from {', '.join(files)}")

    return int(bool(commits or files))


if __name__ == "__main__":
    from lint_cache import LintCache

    cache = LintCache()
    result = main(cache)
    cache.flush()
    sys.exit(result)
