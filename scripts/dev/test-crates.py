#!/usr/bin/env python3
"""Resolve crate names, then run nextest (and doctests) for them inside the sandbox.

    scripts/dev/test-crates.py [-p NAME]... [--changed] [FILTER|-- ARGS]...

NAME is a package name (`stilra-wlclient`), a short name (`wlclient`: `stilra-` prefix
optional) or a crate directory (`libs/protocol/wlclient`). An unknown name fails before
cargo starts and lists the nearest matches. `--changed` tests the crates affected by the
working tree against main, with lint's workspace fallback rules. Doctests (which nextest
cannot run) run in a second pass only for library crates whose sources contain examples;
`--no-doc` skips that pass (`just test-crates` passes it: the worker loop leaves doctests to
the gate, merge and `just test`), a later `--doc` restores it.
"""

import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/checks"))

# Same feature set as `cargo flow-build`; a different one rebuilds sys and its dependents.
FEATURES = ["--features", "stilra-sys/test-switches"]
FEATURE_PACKAGE = "stilra-sys"
LINKER = ["--config", "target.x86_64-unknown-linux-gnu.linker='mold-linker'"]
DOC_EXAMPLE = re.compile(r"^\s*//[/!].*```", re.MULTILINE)
CACHE = ROOT / ".target/dev-env/packages.json"


def manifest_key():
    """Signature of every workspace manifest and the lock file: stat only, no cargo."""
    names = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "Cargo.lock", "*Cargo.toml"], cwd=ROOT
    )
    entries = []

    for name in sorted(filter(None, names.decode().split("\0"))):
        stat = (ROOT / name).stat()
        entries.append([name, stat.st_mtime_ns, stat.st_size])

    return entries


def metadata():
    """Return `cargo metadata --no-deps`, cached until a manifest or the lock changes."""
    key = manifest_key()

    try:
        cached = json.loads(CACHE.read_text())

        if cached["key"] == key:
            return cached["metadata"]
    except (OSError, ValueError, KeyError):
        pass

    data = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"], cwd=ROOT
        )
    )
    CACHE.parent.mkdir(parents=True, exist_ok=True)
    CACHE.write_text(json.dumps({"key": key, "metadata": data}))

    return data


def aliases(package):
    """Every spelling that selects a package."""
    directory = Path(package["manifest_path"]).parent.relative_to(ROOT).as_posix()
    name = package["name"]
    short = name.removeprefix("stilra-")

    return {name, short, directory, Path(directory).name}


def resolve(names, packages):
    """Map user spellings to package names; return (resolved, errors)."""
    table = {}

    for package in packages:
        for alias in aliases(package):
            table.setdefault(alias, set()).add(package["name"])

    resolved, errors = [], []

    for raw in names:
        key = raw.strip().rstrip("/").removeprefix("./")
        # Exact package names win over short names that happen to collide.
        exact = {package["name"] for package in packages if package["name"] == key}
        found = exact or table.get(key, set())

        if len(found) == 1:
            resolved.append(next(iter(found)))
        elif found:
            errors.append(f"{raw}: ambiguous, use one of {', '.join(sorted(found))}")
        else:
            near = difflib.get_close_matches(key, table, n=4, cutoff=0.5)
            hint = (
                f"; nearest: {', '.join(sorted({n for a in near for n in table[a]}))}"
                if near
                else ""
            )
            errors.append(f"{raw}: unknown crate{hint}")

    return resolved, errors


def parse(arguments):
    """Split arguments into package spellings, --changed, and cargo/nextest arguments."""
    names, rest, changed = [], [], False
    iterator = iter(arguments)

    for argument in iterator:
        if argument == "--changed":
            changed = True
        elif argument in {"-p", "--package"}:
            names.append(next(iterator, ""))
        elif argument.startswith("--package="):
            names.append(argument.split("=", 1)[1])
        elif argument.startswith("-p") and len(argument) > 2:
            names.append(argument[2:])
        else:
            rest.append(argument)

    return names, changed, rest


def affected(data):
    """Crates affected by the working tree; None means the whole workspace."""
    from scope import affected_set

    return affected_set(data)


def has_doctests(package):
    """A library crate with an example in a doc comment."""
    kinds = {kind for target in package["targets"] for kind in target["kind"]}

    if not kinds & {"lib", "rlib", "proc-macro"}:
        return False

    source = Path(package["manifest_path"]).parent / "src"

    return any(
        DOC_EXAMPLE.search(path.read_text(errors="replace")) for path in source.rglob("*.rs")
    )


def nextest_command(selected, filters, positional, flags, threads):
    """The nextest argv. `--features pkg/feat` only resolves for selected packages, so a -p set
    without the feature's package adds it and filters its own tests back out. A run that
    selects no tests passes: a crate may have none."""
    scope = [arg for name in selected for arg in ("-p", name)] or ["--workspace"]
    extra = []

    if selected and FEATURE_PACKAGE not in selected:
        scope += ["-p", FEATURE_PACKAGE]
        extra = ["-E", f"not package({FEATURE_PACKAGE})"]

    return [
        "cargo", "nextest", "run", "--cargo-profile", "flow", *FEATURES, *LINKER, "--locked",
        "--no-fail-fast", "--retries", "1", "--no-tests", "pass", "--test-threads", threads,
        "--status-level", "retry", "--final-status-level", "fail", *scope, *extra, *filters,
        *positional,
        *(["--", *flags] if flags else []),
    ]  # fmt: skip


def sandboxed(name, command, timeout):
    threads = os.environ.get("RUST_TEST_THREADS", "2")
    wrapped = [
        "timeout", "-k", "10", timeout, "scripts/dev/run", name, "--",
        "scripts/dev/sandbox", "env", f"RUST_TEST_THREADS={threads}", *command,
    ]  # fmt: skip

    return subprocess.run(wrapped, cwd=ROOT).returncode


def main():
    arguments = sys.argv[1:]
    run_docs = True

    for flag in [a for a in arguments if a in {"--doc", "--no-doc"}]:
        run_docs = flag == "--doc"

    names, changed, rest = parse([a for a in arguments if a not in {"--doc", "--no-doc"}])
    data = metadata()
    packages = data["packages"]
    selected, errors = resolve(names, packages)

    if errors:
        print("\n".join(f"test-crates: {error}" for error in errors), file=sys.stderr)
        return 2

    if changed and not names:
        crates = affected(data)

        if crates is not None and not crates:
            print("test-crates: no affected crates")
            return 0

        selected = sorted(crates) if crates is not None else []

    split = rest.index("--") if "--" in rest else len(rest)
    filters, tail = rest[:split], rest[split:]
    positional = [a for a in tail[1:] if not a.startswith("-")]
    flags = [a for a in tail[1:] if a.startswith("-")]
    timeout = os.environ.get("FLOW_TEST_TIMEOUT", "1800")
    threads = os.environ.get("RUST_TEST_THREADS", "2")
    nextest = nextest_command(selected, filters, positional, flags, threads)
    code = sandboxed("test-crates", nextest, timeout)

    # nextest treats "no tests to run" as a failure; a filter can legitimately match none.
    docs = [
        package["name"]
        for package in packages
        if (not selected or package["name"] in selected) and has_doctests(package)
    ]

    if run_docs and docs and not positional:
        doc_scope = [arg for name in docs for arg in ("-p", name)]
        doc = ["cargo", "flow-test", "--quiet", "--locked", "--doc", *doc_scope, *tail]
        code = sandboxed("test-crates-doc", doc, timeout) or code

    return code


if __name__ == "__main__":
    sys.exit(main())
