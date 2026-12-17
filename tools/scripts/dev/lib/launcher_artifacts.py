"""Bind artifact ownership to known compiler bytes and repair exact native outputs."""

import os
import stat
from contextlib import ExitStack


def compiler_key(state, digest):
    compiler = state["compiler"]
    if not compiler:
        return None
    library = os.path.join(compiler["sysroot"], "lib")
    executables = set(compiler["executables"])
    files = [
        (path, os.path.realpath(path), record[0][6:8], record[1])
        for path, record in state["files"].items()
        if path in executables or path.startswith(library + os.sep)
    ]
    directories = [
        (path, record[0][6:8], record[1])
        for path, record in state["directories"].items()
        if path == library or path.startswith(library + os.sep)
    ]
    if any(record[3] is None for record in files):
        return None
    return digest([compiler, sorted(files), sorted(directories)])


def artifacts_match(owner, identity):
    try:
        return owner.get("artifacts") and all(
            identity(path) == record for path, record in owner["artifacts"]
        )
    except (OSError, AttributeError, KeyError, TypeError, ValueError):
        return False


def ownership(state, tool, artifacts, owners, digest, identity):
    local = {
        os.path.join(state["root"], relative, "Cargo.toml"): name
        for name, relative in state["components"].items()
    }
    dirty = set()
    for item in artifacts:
        key = digest(item["filenames"])
        manifest = item["manifest_path"]
        name = local.get(manifest)
        signature = [state["root"], state["codes"][name]] if name else None
        owner = owners.get(key, {})
        if not isinstance(owner, dict):
            owner = {}
        current = artifacts_match(owner, identity)
        compiler_owned = (
            state["compiler_key"] is not None
            and owner.get("compiler") == state["compiler_key"]
            and owner.get("manifest") == manifest
            and current
        )
        source_owned = name is None or (owner.get("signature") == signature and current)
        if item.get("fresh") is not False and not (compiler_owned and source_owned):
            if state["compiler_key"] is None:
                raise ValueError(
                    "cannot attest reused artifacts for a redirected or unidentified "
                    f"compiler: {item['package_id']} ({manifest}); clean development "
                    "artifacts with Cargo, then rerun the launcher"
                )
            if name:
                dirty.add(
                    "stilra-tool-common" if name == "common" else "stilra-" + name
                )  # tool or reviewed library (stilra-score)
            elif item["target"]["name"] == "regex_lite" and os.path.dirname(
                manifest
            ) in state.get("registry", []):
                dirty.add("regex-lite@0.1.9")
            else:
                raise ValueError(
                    "compiler ownership changed for an unsupported dependency "
                    f"{item['package_id']} ({manifest}); clean that dependency's "
                    "development artifacts with Cargo, then rerun the launcher"
                )
            continue
        # These proofs stay in memory until every unit and input passes final validation.
        owners[key] = {
            "signature": signature,
            "compiler": state["compiler_key"],
            "manifest": manifest,
            "artifacts": [[path, identity(path)] for path in item["filenames"]],
        }
    if dirty:
        dirty.add("stilra-" + tool)
    return sorted(dirty)


class Unsafe(ValueError):
    """Exact in-place invalidation is not provable; let Cargo clean the crate instead."""


def unsafe():
    raise Unsafe(
        "cannot safely invalidate reused regex-lite development artifacts; "
        "clean their development outputs with Cargo, then rerun the launcher"
    )


def stat_identity(value):
    return [
        value.st_dev,
        value.st_ino,
        value.st_mode,
        value.st_size,
        value.st_mtime_ns,
        value.st_ctime_ns,
    ]


def library(state, units, build, identity):
    if (state.get("compiler") or {}).get("version") != "1.100.1":
        unsafe()
    selected = [
        item
        for item in units
        if item["target"]["name"] == "regex_lite"
        and os.path.dirname(item["manifest_path"]) in state.get("registry", [])
    ]
    if len(selected) != 1:
        unsafe()
    item = selected[0]
    paths = item["filenames"]
    # Cargo 1.100.1 omits this JSON field and disables incremental for registry sources.
    if (
        item["target"]["kind"] != ["lib"]
        or item["profile"].get("incremental", False) is not False
        or len(paths) != 2
        or sorted(os.path.splitext(path)[1] for path in paths) != [".rlib", ".rmeta"]
    ):
        unsafe()
    records = []
    for path in paths:
        resolved = os.path.realpath(path)
        parent = os.path.dirname(resolved)
        parts = os.path.relpath(parent, build).split(os.sep)
        if (
            len(parts) != 5
            or parts[:3] != ["debug", "build", "regex-lite"]
            or parts[4] != "out"
            or os.path.basename(resolved)
            != "libregex_lite-" + parts[3] + os.path.splitext(resolved)[1]
        ):
            unsafe()
        record = identity(path)
        if not stat.S_ISREG(record[2]):
            unsafe()
        records.append((path, resolved, record))
    parents = {os.path.dirname(record[1]) for record in records}
    if len(parents) != 1:
        unsafe()
    parent = parents.pop()
    return records, parent, identity(parent)


def invalidate(state, units, directories, locked, identity, directory_lock):
    target, build = [os.path.realpath(path) for path in directories]
    if sorted({target, build}) != locked:
        unsafe()
    records, parent, parent_identity = library(state, units, build, identity)
    paths = [
        os.path.join(build, "debug/.cargo-build-lock"),
        os.path.join(target, "debug/.cargo-lock"),
        os.path.join(target, "debug/.cargo-artifact-lock"),
    ]
    with ExitStack() as stack:
        handles = []
        for path in paths:
            if os.path.realpath(path) != path or not os.path.isfile(path):
                unsafe()
            handles.append(stack.enter_context(directory_lock(path)))
        if sorted({os.path.realpath(path) for path in directories}) != locked:
            unsafe()
        if any(
            identity(path) != stat_identity(os.fstat(handle.fileno()))
            for path, handle in zip(paths, handles, strict=True)
        ):
            unsafe()
        descriptor = os.open(parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        stack.callback(os.close, descriptor)
        if stat_identity(os.fstat(descriptor)) != parent_identity:
            unsafe()
        for path, resolved, record in records:
            if (
                os.path.realpath(path) != resolved
                or identity(path) != record
                or stat_identity(
                    os.stat(
                        os.path.basename(resolved),
                        dir_fd=descriptor,
                        follow_symlinks=False,
                    )
                )
                != record
            ):
                unsafe()
        for _path, resolved, _record in records:
            os.unlink(os.path.basename(resolved), dir_fd=descriptor)
