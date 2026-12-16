"""Check the build worktree a stress run left behind, by the mode its manifest records."""

import re
import subprocess
from pathlib import Path

from stress_command import DEVENV

CACHE_BASE = Path(DEVENV).parent
ENTRY = re.compile(r"[0-9a-f]{32}")


def git(tree, *args):
    return subprocess.run(
        ["git", "-C", str(tree), *args], check=True, capture_output=True, text=True
    ).stdout.strip()


def verify_worktree(manifest, revision, base=CACHE_BASE):
    """Cached: kept in the build cache as a clean checkout of `revision`. Uncached: removed."""
    cached = manifest["worktree_cached"]
    assert isinstance(cached, bool), manifest
    tree = Path(manifest["worktree"])
    in_cache = tree.name == "tree" and tree.parent.parent == base
    assert in_cache == cached, (cached, tree)
    if not cached:
        assert not tree.exists(), tree
        return
    assert ENTRY.fullmatch(tree.parent.name), tree
    assert tree.is_dir(), tree
    assert git(tree, "rev-parse", "HEAD") == revision, tree
    assert git(tree, "status", "--porcelain", "--untracked-files=normal") == "", tree
