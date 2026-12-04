"""Find working-tree sources for readability and Python style checks."""

from pathlib import Path
import subprocess


def source_files():
    """Use the same working tree as lint, including new, untracked source."""
    output = subprocess.check_output(
        [
            "git",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "scripts",
            "packages",
            "shared",
        ]
    )

    for name in sorted(set(output.decode().split("\0")) - {""}):
        path = Path(name)

        if path.is_file() and path.suffix in {".rs", ".py"}:
            yield path
        elif path.parent == Path("scripts") and not path.suffix and path.is_file():
            with path.open("rb") as stream:
                if stream.readline().startswith(b"#!/usr/bin/env python"):
                    yield path
