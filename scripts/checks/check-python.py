#!/usr/bin/env python3
"""Check Python style and require format coverage for newly added files."""

from pathlib import Path
import re
import subprocess
import sys

from lint_cache import LintCache, executable
from quality_sources import source_files, working_files

FORMAT_LIST = Path("scripts/checks/python-format-files")


def run_ruff(cache, paths, arguments, version):
    def inspect(missing):
        subprocess.run(["ruff", *arguments, "--quiet", *map(str, missing)], check=True)

        return {}

    cache.batch("ruff-" + arguments[0], sorted(paths), version, inspect)


def check(cache, paths):
    files = {str(path) for path in paths if path.suffix != ".rs"}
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

    config_names = {"ruff.toml", ".ruff.toml", "pyproject.toml"}
    configs = {}
    root = Path.cwd()
    directories = {parent for name in files for parent in (root / name).parents}

    for directory in directories:
        for name in config_names:
            config = directory / name

            if config.is_file():
                configs[str(config)] = cache.digest(config)

    # Extended configurations can live outside the discovered directories.
    version = [executable("ruff"), cache.version("check-python.py"), configs]

    if any(re.search(r"(?m)^\s*extend\s*=", Path(name).read_text()) for name in configs):
        subprocess.run(["ruff", "check", "--quiet", *sorted(files)], check=True)
        selected = sorted(files & enabled)

        if selected:
            subprocess.run(["ruff", "format", "--check", "--quiet", *selected], check=True)

        return

    run_ruff(cache, files, ["check"], version)
    run_ruff(cache, files & enabled, ["format", "--check"], version)


if __name__ == "__main__":
    cache = LintCache()
    check(cache, source_files(working_files("scripts", "packages", "libs")))
    cache.flush()
