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


def input_links(digest, path, depth=0):
    if depth >= 40:
        raise RuntimeError(f"cyclic or excessive Nix input symlink: {path}")
    path = path.absolute()
    prefix = Path(path.anchor)
    for part in path.parts[1:]:
        prefix /= part
        if prefix.is_symlink():
            target = os.readlink(prefix)
            digest.update(b"link\0" + os.fsencode(prefix) + b"\0")
            digest.update(os.fsencode(target) + b"\0")
            input_links(digest, prefix.parent / target, depth + 1)
    digest.update(b"resolved\0" + os.fsencode(path) + b"\0")
    digest.update(os.fsencode(path.resolve(strict=True)) + b"\0")


def input_tree(digest, root, path, ancestors=()):
    metadata = path.lstat()
    if stat.S_ISLNK(metadata.st_mode):
        input_links(digest, path)
        metadata = path.stat()
    name = os.fsencode(path.relative_to(root)) + b"\0"
    if stat.S_ISDIR(metadata.st_mode):
        identity = metadata.st_dev, metadata.st_ino
        if identity in ancestors:
            raise RuntimeError(f"cyclic Nix input directory: {path}")
        digest.update(b"directory\0" + name)
        for child in sorted(path.iterdir()):
            input_tree(digest, root, child, (*ancestors, identity))
    elif stat.S_ISREG(metadata.st_mode):
        contents = hashlib.sha256()
        with path.open("rb") as source:
            for block in iter(lambda: source.read(64 * 1024), b""):
                contents.update(block)
        digest.update(b"file\0" + name + contents.digest() + b"\0")
    else:
        raise RuntimeError(f"unsupported Nix input: {path}")


def input_key(root, installable):
    digest = hashlib.sha256(b"stilra-nix-prep-v2\0" + installable.encode() + b"\0")
    for name in ("flake.nix", "flake.lock", "nix"):
        path = root / name
        if name != "nix" and not path.is_file():
            raise RuntimeError(f"required Nix input is not a regular file: {path}")
        input_tree(digest, root, path)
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
