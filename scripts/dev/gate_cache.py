"""Pass cache for the local gate runner: keyed by tree hash and environment, clean trees only.

Only `scripts/dev/gate.py` writes entries, and only for stages that passed on a tree that
stayed clean and unchanged while the stage ran. Failures are never recorded. The directory
lives in the worktree's own `.target`, so another worktree (the lead re-checking a worker's
branch) never reads it: the cache only skips a runner's repeated runs of an identical tree.
"""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from check_gate_cache import add_external, suite_environment

ENV_PREFIXES = (
    "PATH", "JOURNEY_", "STILRA_", "WM_", "RUST", "CARGO", "LD_", "VK_", "FONTCONFIG",
    "XDG_DATA_DIRS", "XDG_CONFIG_DIRS", "XKB", "DBUS_TEST", "FLOW_",
)  # fmt: skip


LINT_COMMAND = ["python3", "scripts/checks/lint.py", "lint"]


def lint_passed(directory):
    """True when `just gate` already linted this exact clean tree (lint covers preflight)."""
    return GateCache(directory, enabled=True).hit("lint", LINT_COMMAND) is not None


def git(*args):
    return subprocess.check_output(["git", *args], stderr=subprocess.DEVNULL).decode().strip()


def tree_hash():
    """Tree hash of HEAD, or None while the working tree has any change."""
    try:
        if git("status", "--porcelain", "--untracked-files=normal"):
            return None

        return git("rev-parse", "HEAD^{tree}")
    except (OSError, subprocess.CalledProcessError):
        return None


def environment_key():
    digest = hashlib.sha256()
    env = {
        name: value for name, value in suite_environment().items() if name.startswith(ENV_PREFIXES)
    }
    toolchain = subprocess.run(["rustc", "-V"], capture_output=True, text=True).stdout
    digest.update(json.dumps([env, os.uname(), len(os.sched_getaffinity(0)), toolchain]).encode())
    add_external(digest)

    return digest.hexdigest()


class GateCache:
    def __init__(self, directory, *, enabled):
        self.directory = Path(directory)
        self.tree = tree_hash() if enabled else None
        self.env = environment_key() if self.tree else None

    @property
    def enabled(self):
        return self.tree is not None

    def path(self, stage, scope):
        key = json.dumps([self.tree, self.env, stage, scope], sort_keys=True)

        return self.directory / f"{stage}-{hashlib.sha256(key.encode()).hexdigest()[:32]}"

    def hit(self, stage, scope):
        """Return the recorded entry of an earlier pass of this stage on this tree, or None."""
        if not self.enabled:
            return None

        try:
            return json.loads(self.path(stage, scope).read_text())
        except (OSError, ValueError):
            return None

    def record(self, stage, scope, seconds):
        """Record a pass, unless the tree changed while the stage ran."""
        if not self.enabled or tree_hash() != self.tree:
            return False

        self.directory.mkdir(parents=True, exist_ok=True)
        entry = {"stage": stage, "seconds": round(seconds, 1), "time": int(time.time())}
        self.path(stage, scope).write_text(json.dumps(entry))

        return True
