"""Find working-tree sources for readability and Python style checks."""

from pathlib import Path
import subprocess

PYTHON_SHEBANGS = (b"#!/usr/bin/env python", b"#!/usr/bin/env -S python")


def source_files(names=None):
    """Use the same working tree as lint, including new, untracked source."""
    if names is None:
        names = working_files()

    for name in names:
        path = Path(name)

        if path.is_file() and path.suffix in {".rs", ".py"}:
            yield path
        elif path.parts[0] == "scripts" and not path.suffix and path.is_file():
            with path.open("rb") as stream:
                if stream.readline().startswith(PYTHON_SHEBANGS):
                    yield path


def working_files(*roots):
    output = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *roots]
    )

    return sorted(set(output.decode().split("\0")) - {""})
