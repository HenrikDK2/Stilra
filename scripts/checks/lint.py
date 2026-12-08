"""Run repository preflight in one process, stopping at the first failed rule."""

import argparse
from importlib import import_module
from pathlib import Path
import subprocess
import sys

from lint_cache import LintCache
from lint_rust import changed_files, crate_directories, run_clippy, run_format
from quality_sources import source_files, working_files


def preflight(cache, mode):
    names = working_files()
    code = [name for name in names if Path(name).parts[0] in {"scripts", "packages", "libs"}]
    paths = list(source_files(code))

    attribution = import_module("check-attribution")
    perf_doc = import_module("check-perf-doc")
    quality = import_module("check-quality")

    if import_module("check-journey").main() or import_module("check-context-budget").main():
        return 1

    if attribution.main(cache) or perf_doc.main(cache):
        return 1

    import_module("check-lines").check(cache, code)
    deps = import_module("check-deps")
    metadata = deps.metadata()
    deps.check(metadata, cache)
    changes = changed_files() if mode == "lint" else None

    for path in sorted(set(paths).intersection(changes or ())):
        if not path.is_symlink():
            quality.inspect(path, True)
            cache.digests.pop(path, None)

    import_module("check-python").check(cache, paths)

    if mode != "docs" and quality.check(cache, paths):
        return 1

    if mode == "lint":
        directories = crate_directories(metadata)
        formatted = run_format(changes, directories)

        if formatted:
            for path in formatted:
                cache.digests.pop(path, None)

            # Rustfmt can add lines and change the layout around statements.
            import_module("check-lines").check(cache, code)

            if quality.check(cache, paths):
                return 1

    import_module("check-docs").check(cache, names)
    references = import_module("check-crates").check(cache, metadata)

    if mode != "docs":
        subprocess.run(["./scripts/checks/shaders"], check=True)

    if mode == "lint":
        run_clippy(changes, directories, references)

    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["lint", "preflight", "docs"])
    args = parser.parse_args()
    cache = LintCache()

    try:
        return preflight(cache, args.mode)
    except subprocess.CalledProcessError as error:
        return error.returncode or 1
    finally:
        cache.flush()


if __name__ == "__main__":
    sys.exit(main())
