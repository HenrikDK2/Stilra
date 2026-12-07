"""Recognize disposable assignment build and tool caches."""

import os


def regular(path):
    return not path.is_symlink() and path.is_file()


def directory(path):
    return not path.is_symlink() and path.is_dir()


def cargo_profile(path):
    if not directory(path):
        return False

    entries = {entry.name: entry for entry in path.iterdir()}

    if not any(regular(path / name) for name in (".cargo-lock", ".cargo-build-lock")):
        return False

    for name, entry in entries.items():
        if name in (".fingerprint", "build", "deps", "incremental") and directory(entry):
            continue

        if name == "examples" and directory(entry) and not any(entry.iterdir()):
            continue

        if not regular(entry):
            return False

        if name in (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"):
            continue

        if name.endswith(".d") and regular(path / name[:-2]):
            continue

        if name + ".d" in entries and os.access(entry, os.X_OK):
            with entry.open("rb") as binary:
                if binary.read(4) == b"\x7fELF":
                    continue

        if (
            name.startswith("lib")
            and name.endswith(".rlib")
            and entry.with_suffix(".d").name in entries
        ):
            with entry.open("rb") as library:
                if library.read(8) == b"!<arch>\n":
                    continue

        return False

    return True


def cargo_target(path):
    if not directory(path):
        return False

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

        if entry.name in ("flow", "debug", "release") and cargo_profile(entry):
            continue

        return False

    return True


def ignored_cache(root, name):
    path = root / name

    if name == ".target/":
        return cargo_target(path)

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
