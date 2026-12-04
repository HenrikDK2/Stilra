"""Executable lookup and client output waiting for the competitor benchmark."""

from pathlib import Path
import shutil


def binary(name):
    """Resolve an executable on PATH or fail with a clear message."""
    found = shutil.which(name)

    if not found:
        raise RuntimeError(f"missing executable {name}")

    return str(Path(found).resolve())


def line(process, prefix):
    """Block until the process prints a line starting with `prefix`."""
    for raw in process.stdout:
        if raw.startswith(prefix):
            return raw.strip()

    raise RuntimeError(f"client exited waiting for {prefix!r}")
