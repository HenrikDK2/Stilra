"""Bounded, inclusive wall-time diagnostics for the sequential source checks."""

from contextlib import contextmanager
import json
import time


PHASES = {
    "source-checks",
    "snapshot",
    "cases",
    "identity-evaluation",
    "identity-assertions",
    "tool-realization",
    "cargo-graphs",
    "graph-setup",
    "materialize",
    "post-patch",
    "metadata",
    "source-bytes",
    "tree-original",
    "tree-filtered",
    "graph-assertions",
    "lockfile-bytes",
    "poison-target",
    "component-cleanup",
}
PACKAGES = {
    "compositor",
    "wallpaper",
    "portal",
    "panel",
    "notifications",
    "lock",
    "osd",
    "files",
    "greeter",
    "polkit",
    "screenshot",
    "image-viewer",
    "stilra-task-manager",
    "stilra-profile",
    "stilra-seek",
    "stilra-samba-admin",
    "stilra-share-guard",
}
COMPONENTS = PACKAGES | {"all", "original"}
ACTIVE = []


def emit(row, started, success):
    # Diagnostic failures must not change a check's result or replace its exception.
    if started is None:
        return
    try:
        row = row | {
            "seconds": (time.monotonic_ns() - started) / 1_000_000_000,
            "success": success,
        }
        print("package-source-timing: " + json.dumps(row), flush=True)
    except Exception:
        pass


@contextmanager
def phase(name, component="all"):
    try:
        started = time.monotonic_ns()
    except Exception:
        started = None
    row = {
        "phase": name if isinstance(name, str) and name in PHASES else "other",
        "component": component
        if isinstance(component, str) and component in COMPONENTS
        else "other",
        "parent": ACTIVE[-1]["phase"] if ACTIVE else None,
        "includes_children": False,
    }
    if ACTIVE:
        ACTIVE[-1]["includes_children"] = True
    ACTIVE.append(row)
    success = False
    try:
        yield
        success = True
    finally:
        ACTIVE.pop()
        emit(row, started, success)
