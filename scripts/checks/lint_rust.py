"""Select Rust lint targets against main and keep the flow Cargo profile."""

import os
from pathlib import Path
import subprocess
import sys

GLOBAL_NAMES = {
    "Cargo.toml",
    "Cargo.lock",
    ".clippy.toml",
    "clippy.toml",
    ".rustfmt.toml",
    "rustfmt.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "flake.nix",
    "flake.lock",
}


def changed_files():
    """Return files changed since main; without a main ref (cloud clones), since HEAD."""
    base = subprocess.run(["git", "merge-base", "main", "HEAD"], capture_output=True, text=True)
    revision = base.stdout.strip() if not base.returncode else "HEAD"

    tracked = subprocess.check_output(
        ["git", "diff", "--no-ext-diff", "--no-renames", "--name-only", "-z", revision]
    )
    untracked = subprocess.check_output(["git", "ls-files", "-z", "-o", "--exclude-standard"])

    return {Path(os.fsdecode(path)) for path in (tracked + untracked).split(b"\0") if path}


def crate_directories(metadata):
    root = Path.cwd()

    return {
        Path(package["manifest_path"]).parent.relative_to(root): package
        for package in metadata["packages"]
    }


def owner(path, directories):
    return next((directories[parent] for parent in path.parents if parent in directories), None)


def affected_crates(changes, directories, references):
    if changes is None:
        return None

    affected = set()

    for path in changes:
        # Manifest changes can alter features unified into otherwise unchanged crates.
        if path.name in GLOBAL_NAMES or path.parts[0] in {".cargo", "nix"}:
            return None

        package = owner(path, directories)

        if package is not None:
            affected.add(package["name"])
        elif path.suffix == ".rs":
            return None

        affected.update(references.get(str(path), ()))

    reverse = {}

    for package in directories.values():
        name = package["name"]

        for dependency in package["dependencies"]:
            reverse.setdefault(dependency["name"], set()).add(name)

    for path, readers in references.items():
        package = owner(Path(path), directories)

        if package is not None:
            reverse.setdefault(package["name"], set()).update(readers)

    pending = list(affected)

    while pending:
        for dependent in reverse.get(pending.pop(), set()) - affected:
            pending.append(dependent)
            affected.add(dependent)

    return affected


def run_format(changes, directories):
    formatted_paths = set()

    if changes is not None:
        for path in sorted(changes):
            if path.suffix == ".rs" and path.is_file() and format_file(path, directories):
                formatted_paths.add(path)

    if changes is None or any(
        path.name in GLOBAL_NAMES or path.parts[0] == ".cargo" for path in changes
    ):
        subprocess.run(["cargo", "fmt", "--all", "--", "--check"], check=True)

    return formatted_paths


def format_file(path, directories):
    package = owner(path, directories)
    edition = package["edition"] if package else "2024"
    # Standard input limits rustfmt to one file. Look up config at the original path.
    config = format_config(path)
    source = path.read_bytes()
    formatted = subprocess.check_output(
        ["rustfmt", "--edition", edition, *config, "--emit", "stdout"],
        input=source,
    )

    if formatted == source:
        return False

    if path.is_symlink():
        sys.exit(f"rustfmt: {path} needs formatting")

    path.write_bytes(formatted)
    print(f"rustfmt: formatted {path}", flush=True)

    return True


def format_config(path):
    for directory in path.parents:
        for name in (".rustfmt.toml", "rustfmt.toml"):
            config = directory / name

            if config.is_file():
                return ["--config-path", str(config)]

    return []


def run_clippy(changes, directories, references):
    crates = affected_crates(changes, directories, references)

    if crates == set():
        return

    scope = (
        ["--workspace"]
        if crates is None
        else [argument for name in sorted(crates) for argument in ("-p", name)]
    )
    subprocess.run(
        [
            "cargo",
            "clippy",
            "--quiet",
            "--locked",
            "--profile",
            "flow",
            *scope,
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        check=True,
    )
