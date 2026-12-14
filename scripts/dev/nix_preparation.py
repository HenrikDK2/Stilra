"""Input identity and atomic completion records for cloud Nix preparation."""

import fcntl
import hashlib
import json
import os
import stat
import tempfile
from contextlib import contextmanager
from pathlib import Path

COMPLETION_VERSION = 2


def input_key(root, installable):
    digest = hashlib.sha256(b"stilra-nix-prep-v1\0" + installable.encode() + b"\0")
    files = [root / "flake.nix", root / "flake.lock"]

    def scan_error(error):
        raise error

    for directory, _, names in os.walk(root / "nix", onerror=scan_error):
        for name in names:
            path = Path(directory) / name
            if stat.S_ISREG(path.stat().st_mode):
                files.append(path)

    for path in sorted(files):
        contents = hashlib.sha256()
        with path.open("rb") as source:
            for block in iter(lambda: source.read(64 * 1024), b""):
                contents.update(block)
        digest.update(os.fsencode(path.relative_to(root)) + b"\0")
        digest.update(contents.digest() + b"\0")

    return digest.hexdigest()


@contextmanager
def preparation_lock(directory):
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / ".cloud-nix-prep.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def required_store_path(path):
    prefix = "/nix/store/"
    if (
        not isinstance(path, str)
        or not path.startswith(prefix)
        or not path[len(prefix) :]
        or "/" in path[len(prefix) :]
        or any(character.isspace() for character in path)
    ):
        raise RuntimeError(f"unresolved Nix store path: {path!r}")
    return path


def read_completion(stamp, key):
    try:
        record = json.loads(stamp.read_text())
        if (
            not isinstance(record, dict)
            or record.get("version") != COMPLETION_VERSION
            or record.get("key") != key
        ):
            return None
        paths = record.get("paths")
        if not isinstance(paths, list):
            return None
        for path in paths:
            required_store_path(path)
        return paths if paths == sorted(set(paths)) else None
    except (OSError, ValueError, RuntimeError):
        return None


def write_completion(stamp, key, paths):
    record = {"version": COMPLETION_VERSION, "key": key, "paths": sorted(paths)}
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            dir=stamp.parent,
            prefix=".cloud-nix-prep.",
            suffix=".new",
            delete=False,
        ) as output:
            temporary = Path(output.name)
            output.write(json.dumps(record, sort_keys=True) + "\n")
        os.replace(temporary, stamp)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
