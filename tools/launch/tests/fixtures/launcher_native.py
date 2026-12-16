"""Exercise precise registry repair across split native roots and unsafe boundaries."""

import copy
import os
import runpy
from contextlib import ExitStack, contextmanager
from pathlib import Path


def reject(module, state, units, directories, locker=None):
    with ExitStack() as stack:
        locked = module["lock"](stack, directories)
        try:
            module["artifacts"].invalidate(
                state,
                units,
                directories,
                locked,
                module["inputs"].identity,
                locker or module["directory_lock"],
            )
        except (OSError, ValueError):
            return
    raise AssertionError("unsafe library invalidation was accepted")


def denials(root, base, state, units, directories):
    module = runpy.run_path(str(root / "tools/scripts/dev/lib/launcher_cache.py"))
    selected = next(item for item in units if item["target"]["name"] == "regex_lite")
    identity = module["inputs"].identity
    before = {path: identity(path) for path in selected["filenames"]}
    copied = copy.deepcopy(selected)
    copied["profile"]["incremental"] = True
    reject(module, state, [copied], directories)
    reject(module, state | {"compiler": {"version": "unknown"}}, units, directories)
    reject(module, state | {"registry": []}, units, directories)
    copied = copy.deepcopy(selected)
    outside = base / "preserved.rlib"
    outside.write_bytes(b"outside native dev outputs")
    copied["filenames"][0] = str(outside)
    reject(module, state, [copied], directories)
    assert outside.read_bytes() == b"outside native dev outputs"
    copied = copy.deepcopy(selected)
    links = Path(directories[1]) / "debug/build/regex-lite/symlink-unit/out"
    links.mkdir(parents=True)
    copied["filenames"] = []
    for path in selected["filenames"]:
        link = links / ("libregex_lite-symlink-unit" + Path(path).suffix)
        link.symlink_to(path)
        copied["filenames"].append(str(link))
    reject(module, state, [copied], directories)
    parent = Path(selected["filenames"][0]).parent
    retained = parent.with_name("retained-output")
    moved = False

    @contextmanager
    def redirect(path):
        nonlocal moved
        if not moved:
            parent.rename(retained)
            parent.symlink_to(retained, target_is_directory=True)
            moved = True
        with module["directory_lock"](path) as handle:
            yield handle

    try:
        reject(module, state, units, directories, redirect)
    finally:
        if moved:
            parent.unlink()
            retained.rename(parent)
    assert all(identity(path) == record for path, record in before.items())


def check(root, base, call, stamp, environment, compiler):
    proxy = base / "compiler-proxy"
    settings = {
        "PATH": str(proxy) + os.pathsep + environment["PATH"],
        "LAUNCHER_TEST_RUSTC": compiler["real_rustc"],
        "LAUNCHER_TEST_RUSTC_LOG": str(base / "compiler-invocations"),
        "CARGO_TARGET_DIR": str(base / "compiler native final"),
        "CARGO_BUILD_BUILD_DIR": str(base / "compiler native build"),
    }
    compiler["install"](proxy, "v1", (proxy / "rustc").stat())
    args = ["build", "--quiet", "--locked", "--message-format=json", "-p"]
    protected_units = compiler["cargo"](
        root, environment | settings, [*args, "fixture-unrelated"]
    )
    protected_units += compiler["cargo"](
        root, environment | settings, [*args, "stilra-dev", "--release"]
    )
    protected = {
        path: compiler["identity"](path)
        for item in protected_units
        for path in item["filenames"]
    }
    assert call(extra=settings)[0]["compiler"] == "old"
    compiler["install"](proxy, "v2", (proxy / "rustc").stat())
    log = Path(settings["LAUNCHER_TEST_RUSTC_LOG"])
    log.write_text("")
    data, commands, _ = call(extra=settings)
    assert data["compiler"] == "new"
    assert commands.count("clean") == 1 and commands.count("build") == 2
    assert {"regex_lite", "stilra_tool_common", "stilra_dev"}.issubset(
        log.read_text().splitlines()
    )
    assert not call(extra=settings)[1]
    assert all(
        compiler["identity"](path) == record for path, record in protected.items()
    )
    units = compiler["cargo"](root, environment | settings, [*args, "stilra-dev"])
    assert all(item["fresh"] for item in units)
    state = stamp(Path(settings["CARGO_TARGET_DIR"]))
    assert state["eligible"]
    denials(root, base, state, units, [state["target"], state["build_directory"]])
    assert all(
        compiler["identity"](path) == record for path, record in protected.items()
    )
