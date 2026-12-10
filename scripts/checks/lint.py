"""Run repository preflight in one process and report every failing rule together."""

import argparse
from importlib import import_module
import json
import os
from pathlib import Path
import subprocess
import sys

from lint_cache import LintCache
from lint_rust import changed_files, crate_directories, run_clippy, run_format
from quality_sources import source_files, working_files

MANIFESTS = {"Cargo.toml", "Cargo.lock"}


class Rules:
    """Run each rule to completion; a failure is recorded, never raised past the rule."""

    def __init__(self):
        self.failed = []

    def run(self, name, rule, *arguments):
        """Return (ok, value). Truthy int results and SystemExit/CalledProcessError fail."""
        try:
            value = rule(*arguments)
        except SystemExit as error:
            self.fail(name, error.code if isinstance(error.code, str) else f"exit {error.code}")
            return False, None
        except subprocess.CalledProcessError as error:
            self.fail(name, f"{' '.join(map(str, error.cmd[:3]))} exit {error.returncode}")
            return False, None

        if isinstance(value, int) and not isinstance(value, bool) and value:
            self.fail(name, "")
            return False, value

        return True, value

    def fail(self, name, message):
        self.failed.append(name)

        if message:
            print(message, file=sys.stderr, flush=True)

        print(f"lint: FAILED {name}", file=sys.stderr, flush=True)


def run_shaders():
    subprocess.run(["./scripts/checks/shaders"], check=True)


def run_context_index():
    """docs/context-index.json names existing headings and covers every behavior section."""
    command = [sys.executable, "scripts/checks/task-context.py", "check"]
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)


def manifests_changed(changes):
    return changes is None or any(path.name in MANIFESTS for path in changes)


def preflight(cache, mode, rules):
    names = working_files()
    code = [name for name in names if Path(name).parts[0] in {"scripts", "packages", "libs"}]
    paths = list(source_files(code))
    changes = changed_files()
    metadata_needed = mode != "docs" or manifests_changed(changes)
    quality = import_module("check-quality")
    directories = metadata = None

    if metadata_needed:
        deps = import_module("check-deps")
        ok, metadata = rules.run("cargo metadata", deps.metadata)
        directories = crate_directories(metadata) if ok else None

    if mode == "lint" and directories is not None:
        # Rustfmt rewrites first so later rules see the final text.
        ok, formatted = rules.run("rustfmt", run_format, changes, directories)

        if ok and formatted:
            listed = ", ".join(map(str, sorted(formatted)))
            print(f"rustfmt rewrote {len(formatted)} files: {listed}")

            for path in formatted:
                cache.digests.pop(path, None)

    rules.run("context budget", import_module("check-context-budget").main)
    rules.run("attribution", import_module("check-attribution").main, cache)
    rules.run("perf doc", import_module("check-perf-doc").main, cache)
    rules.run("virtual clock time", import_module("check-vclock-time").main)
    rules.run("line limit", import_module("check-lines").check, cache, code)

    if metadata is not None:
        rules.run("dependency policy", import_module("check-deps").check, metadata, cache)

    if mode == "lint":
        for path in sorted(set(paths).intersection(changes)):
            if not path.is_symlink():
                quality.inspect(path, True)
                cache.digests.pop(path, None)

    rules.run("python format list", import_module("check-python").check, cache, paths)

    if mode != "docs":
        rules.run("code quality", quality.check, cache, paths)

    rules.run("docs", import_module("check-docs").check, cache, names)
    rules.run("context index", run_context_index)
    references = None

    if metadata is not None:
        crates = import_module("check-crates")
        _, references = rules.run("crate graph", crates.check, cache, metadata)

    if mode != "docs":
        rules.run("shaders", run_shaders)

    if mode == "lint" and directories is not None and references is not None:
        rules.run("clippy", run_clippy, changes, directories, references)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["lint", "preflight", "docs"])
    args = parser.parse_args()
    cache = LintCache()
    rules = Rules()

    try:
        preflight(cache, args.mode, rules)
    finally:
        cache.flush()

    if rules.failed:
        print(f"lint: {len(rules.failed)} rules failed: {', '.join(rules.failed)}", file=sys.stderr)
        return 1

    record_pass(args.mode)

    return 0


def record_pass(mode):
    """Note that this clean tree passed, for the worker Stop hook (`worker-stop-guard.py`)."""
    if mode == "preflight":
        return

    def git(*args):
        return subprocess.run(["git", *args], capture_output=True, text=True).stdout.strip()

    if git("status", "--porcelain", "--untracked-files=normal"):
        return

    tree = git("rev-parse", "HEAD^{tree}")
    target = Path(os.environ.get("CARGO_TARGET_DIR") or ".target") / "gate-cache"
    target.mkdir(parents=True, exist_ok=True)
    (target / f"lint-pass-{tree[:32]}").write_text(json.dumps({"tree": tree, "mode": mode}))


if __name__ == "__main__":
    sys.exit(main())
