#!/usr/bin/env python3
"""Check Python style and require format coverage for newly added files."""

from pathlib import Path
import subprocess
import sys

from quality_sources import source_files

FORMAT_LIST = Path("scripts/checks/python-format-files")


def main():
    files = {str(path) for path in source_files() if path.suffix != ".rs"}
    subprocess.run(["ruff", "check", *sorted(files)], check=True)
    enabled = set()
    legacy = set()

    for entry in FORMAT_LIST.read_text().splitlines():
        if entry.startswith("legacy "):
            legacy.add(entry.removeprefix("legacy "))
        else:
            enabled.add(entry)

    missing = files - enabled - legacy

    if missing:
        sys.exit(f"Add new files to {FORMAT_LIST}: {', '.join(sorted(missing))}")

    selected = sorted(files & enabled)

    if selected:
        subprocess.run(["ruff", "format", "--check", *selected], check=True)


if __name__ == "__main__":
    main()
