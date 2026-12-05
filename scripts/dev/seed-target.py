#!/usr/bin/env python3
"""Seed empty worktree profiles from the primary checkout's Cargo build cache."""

import fcntl
import functools
import io
import json
import os
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path


def git(root, *args):
    return subprocess.check_output(["git", "-C", root, *args], stderr=subprocess.DEVNULL)


def packages(root):
    manifests = git(root, "ls-files", "-z", "--", "**/Cargo.toml").split(b"\0")
    result = {}

    for path in filter(None, manifests):
        manifest = Path(os.fsdecode(path))
        package = tomllib.loads((root / manifest).read_text()).get("package")

        if package:
            result[package["name"]] = manifest.parent

    return result


@functools.cache
def matching_input(primary, worktree, relative):
    donor = primary / relative
    local = worktree / relative

    if donor.resolve() != donor or local.resolve() != local:
        raise ValueError("symlinked compiler input")

    donor_stat = donor.stat()
    local_stat = local.stat()

    if not stat.S_ISREG(donor_stat.st_mode) or not stat.S_ISREG(local_stat.st_mode):
        raise ValueError("nonregular compiler input")

    if donor.read_bytes() != local.read_bytes():
        raise ValueError("changed compiler input")

    if (
        donor.stat().st_ctime_ns != donor_stat.st_ctime_ns
        or local.stat().st_ctime_ns != local_stat.st_ctime_ns
    ):
        raise ValueError("compiler input changed while reading")

    return donor_stat.st_mtime_ns, local_stat.st_mtime_ns


def rebase_dep_info(info, primary, worktree, package):
    """Translate Cargo dep-info v1 and advance its mtime only for verified inputs."""
    original = info.stat()
    encoded = io.BytesIO(info.read_bytes())
    header = encoded.read(10)

    if header[:6] != b"\x01\0\0\0\xff\x01":
        raise ValueError("unsupported Cargo dep-info")

    count = struct.unpack_from("<I", header, 6)[0]

    if not count:
        raise ValueError("workspace unit has no tracked compiler inputs")

    output = bytearray(header)
    latest = original.st_mtime_ns

    for _ in range(count):
        kind, length = struct.unpack("<BI", encoded.read(5))
        path = Path(os.fsdecode(encoded.read(length)))

        if encoded.read(1) != b"\0":
            raise ValueError("unsupported Cargo dep-info checksum")

        if kind == 0 and not path.is_absolute() and ".." not in path.parts:
            relative = package / path
        elif kind == 1 and path.is_absolute():
            normalized = Path(os.path.normpath(path))

            if not normalized.is_relative_to(primary) or path.resolve() != normalized:
                raise ValueError("compiler input outside workspace")

            relative = normalized.relative_to(primary)
            path = worktree / relative
        else:
            raise ValueError("compiler input outside workspace")

        donor_time, local_time = matching_input(primary, worktree, relative)

        if donor_time > original.st_mtime_ns:
            raise ValueError("stale donor input")

        latest = max(latest, local_time)
        path_bytes = os.fsencode(path)
        output.extend(struct.pack("<BI", kind, len(path_bytes)))
        output.extend(path_bytes)
        output.append(0)

    output.extend(encoded.read())
    info.write_bytes(output)
    os.utime(info, ns=(original.st_atime_ns, latest))


def rebase_fingerprints(build, primary, worktree, donor_packages, local_packages, source_roots):
    matching_input.cache_clear()

    for package in donor_packages:
        for fingerprint in (build / package).glob("*/fingerprint/run-build-script-*"):
            fingerprint.unlink()

    for info in build.glob("*/*/fingerprint/dep-*"):
        unit = info.parents[1]
        package_name = unit.parent.name
        package = donor_packages.get(package_name)

        if package is None:
            continue

        try:
            if local_packages.get(package_name) != package:
                raise ValueError("package moved")

            # Cargo drops some compiler-supplied env dependencies from its own
            # dep-info, including paths that Rust code can embed with env!().
            for rustc_info in (unit / "out").glob("*.d"):
                if any(
                    line.startswith(b"# env-dep:") and any(root in line for root in source_roots)
                    for line in rustc_info.read_bytes().splitlines()
                ):
                    raise ValueError("compiler embedded donor path")

            rebase_dep_info(info, primary, worktree, package)
        except (OSError, ValueError, struct.error):
            info.unlink()


def check_units(build, workspace_packages):
    """Keep local metadata-only targets and the host units they depend on."""
    entries = {}
    pending = []

    for metadata in build.glob("*/*/fingerprint/*.json"):
        unit = metadata.parents[1]

        try:
            checksum = int.from_bytes(bytes.fromhex(metadata.with_suffix("").read_text()), "little")
            dependencies = [dep[3] for dep in json.loads(metadata.read_text())["deps"]]
        except (OSError, ValueError, KeyError, IndexError, TypeError):
            continue

        entries[checksum] = (unit, dependencies)

        if unit.parent.name in workspace_packages and (unit / "out").is_dir():
            outputs = list((unit / "out").iterdir())

            if any(path.suffix == ".rmeta" for path in outputs) and all(
                path.suffix in (".rmeta", ".d") for path in outputs
            ):
                pending.append(checksum)

    seen = set()
    keep = {build: set()}

    while pending:
        checksum = pending.pop()

        if checksum in seen or checksum not in entries:
            continue

        seen.add(checksum)
        unit, dependencies = entries[checksum]
        keep[build].add(unit.parent.name)
        keep.setdefault(unit.parent, set()).add(unit.name)
        pending.extend(dependencies)

    return keep


def seed(primary, worktree, profile, donor_packages, local_packages, source_roots):
    donor = primary / ".target" / profile
    target = worktree / ".target"
    destination = target / profile

    if destination.exists() or not (donor / "build").is_dir():
        return

    if donor.resolve() != donor or target.resolve() != target:
        return

    # Cargo holds this lock while it updates build units. Open read-only so seeding
    # cannot create a lock file or write into the donor, even on older Cargo layouts.
    with (donor / ".cargo-build-lock").open("rb") as donor_lock:
        fcntl.flock(donor_lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        build = donor / "build"
        # A dev build can occupy gigabytes without providing Clippy metadata.
        # Follow Cargo's stored dependency hashes so host tools stay available.
        keep = check_units(build, donor_packages) if profile == "debug" else {}

        if keep and not keep[build]:
            return

        def ignore(directory, names):
            included = keep.get(Path(directory))
            return set(names) - included if included is not None else []

        with tempfile.TemporaryDirectory(prefix=".seed-", dir=target) as staging:
            staged_profile = Path(staging) / profile
            shutil.copytree(
                build,
                staged_profile / "build",
                ignore=ignore,
                symlinks=True,
            )

            if any(path.is_symlink() for path in staged_profile.rglob("*")):
                return

            rebase_fingerprints(
                staged_profile / "build",
                primary,
                worktree,
                donor_packages,
                local_packages,
                source_roots,
            )
            staged_profile.rename(destination)


def main():
    if any(
        name in os.environ
        for name in (
            "CARGO_TARGET_DIR",
            "CARGO_BUILD_TARGET_DIR",
            "CARGO_BUILD_BUILD_DIR",
            "WM_COLD_TARGET",
        )
    ):
        return

    worktree = Path(os.fsdecode(git(".", "rev-parse", "--show-toplevel").strip())).resolve()
    common = Path(
        os.fsdecode(
            git(worktree, "rev-parse", "--path-format=absolute", "--git-common-dir").strip()
        )
    )
    primary = common.parent.resolve()

    if common.name != ".git" or primary == worktree:
        return

    target = worktree / ".target"

    if target.resolve() != target:
        return

    target.mkdir(exist_ok=True)

    # Lock the directory itself so a cold fallback leaves no marker. Another
    # developer shell must finish seeding before its Cargo command can start.
    lock = os.open(target, os.O_RDONLY | os.O_DIRECTORY)

    try:
        fcntl.flock(lock, fcntl.LOCK_EX)

        if any(target.iterdir()):
            return

        donor_packages = packages(primary)
        local_packages = packages(worktree)
        worktrees = git(worktree, "worktree", "list", "--porcelain", "-z").split(b"\0")
        local = b"worktree " + os.fsencode(worktree)
        source_roots = [
            entry.removeprefix(b"worktree ")
            for entry in worktrees
            if entry.startswith(b"worktree ") and entry != local
        ]

        for profile in ("flow", "debug"):
            try:
                seed(primary, worktree, profile, donor_packages, local_packages, source_roots)
            except BlockingIOError:
                continue
    finally:
        os.close(lock)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Cargo cache seed skipped: {error}", file=sys.stderr)
