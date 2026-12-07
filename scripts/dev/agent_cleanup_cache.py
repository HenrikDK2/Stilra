"""Recognize disposable assignment build and tool caches."""

import os


def regular(path):
    return not path.is_symlink() and path.is_file()


def directory(path):
    return not path.is_symlink() and path.is_dir()


def known_profile_entry(path, entry, entries):
    name = entry.name

    if name in (".fingerprint", "build", "deps", "incremental") and directory(entry):
        return True

    if name == "examples" and directory(entry) and not any(entry.iterdir()):
        return True

    if not regular(entry):
        return False

    if name in (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"):
        return True

    if name.endswith(".d") and regular(path / name[:-2]):
        return True

    if name + ".d" in entries and os.access(entry, os.X_OK):
        with entry.open("rb") as binary:
            if binary.read(4) == b"\x7fELF":
                return True

    if (
        name.startswith("lib")
        and name.endswith(".rlib")
        and entry.with_suffix(".d").name in entries
    ):
        with entry.open("rb") as library:
            return library.read(8) == b"!<arch>\n"

    return False


def profile_unknown(path):
    """Entries of a Cargo profile that are not Cargo output; None if not a profile."""
    if not directory(path):
        return None

    entries = {entry.name: entry for entry in path.iterdir()}

    if not any(regular(path / name) for name in (".cargo-lock", ".cargo-build-lock")):
        return None

    return [entry for entry in entries.values() if not known_profile_entry(path, entry, entries)]


def target_unknown(path):
    """Smallest paths under a Cargo target directory that hold unknown content.

    Recognized Cargo output stays for worktree removal, so retention keeps only
    captures and other user files, not whole build trees.
    """
    if not directory(path):
        return [path]

    unknown = []

    for entry in path.iterdir():
        if entry.name in (".seed-head", ".rustc_info.json", "CACHEDIR.TAG") and regular(entry):
            continue

        if entry.name == "tmp" and directory(entry) and not any(entry.iterdir()):
            continue

        if (
            entry.name == "lint"
            and directory(entry)
            and all(item.name == "results.json" and regular(item) for item in entry.iterdir())
        ):
            continue

        if entry.name in ("flow", "debug", "release"):
            inner = profile_unknown(entry)

            if inner is not None:
                unknown.extend(inner)
                continue

        unknown.append(entry)

    return unknown


def ignored_cache(root, name):
    path = root / name

    if name == ".ruff_cache/" and directory(path):
        return all(
            (entry.name in (".gitignore", "CACHEDIR.TAG") and regular(entry))
            or (
                directory(entry)
                and all(part.isdecimal() for part in entry.name.split("."))
                and all(item.name.isdecimal() and regular(item) for item in entry.iterdir())
            )
            for entry in path.iterdir()
        )

    if path.name == "__pycache__" and directory(path):
        return all(regular(entry) and entry.suffix == ".pyc" for entry in path.iterdir())

    return False


def unknown_ignored(root, name):
    """Ignored paths under `name` that need retention."""
    if name == ".target/":
        return target_unknown(root / name)

    return [] if ignored_cache(root, name) else [root / name]
