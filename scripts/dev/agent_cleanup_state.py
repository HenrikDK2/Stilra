"""Read Git checkout identity and native Paseo workspace inventory."""

import json
import os
import shutil
import subprocess
from pathlib import Path

from agent_cleanup_cache import ignored_cache


def run(*args, cwd=None, data=None, check=True):
    return subprocess.run(
        args, cwd=cwd, input=data, capture_output=True, text=True, timeout=150, check=check
    )


def git(*args, cwd=None, data=None):
    return run("git", *args, cwd=cwd, data=data).stdout.rstrip("\n")


def oid(ref):
    result = run("git", "show-ref", "--exists", ref, check=False)

    if result.returncode == 2:
        return None

    result.check_returncode()

    return git("show-ref", "--verify", "--hash", ref)


def ancestor(first, second):
    result = run("git", "merge-base", "--is-ancestor", first, second, check=False)

    if result.returncode == 1:
        return False

    result.check_returncode()

    return True


def paseo(*args):
    home = Path(os.environ.get("PASEO_HOME") or Path.home() / ".paseo").expanduser()
    supplied = os.environ.get("PASEO_CLI", "").strip()
    executable = shutil.which(supplied) if os.path.isabs(supplied) else None

    return json.loads(run(executable or "paseo", *args, "--home", str(home), "--json").stdout)


def worktrees():
    trees = {}

    for block in git("worktree", "list", "--porcelain", "-z").split("\0\0"):
        if block:
            fields = dict(line.partition(" ")[::2] for line in block.split("\0"))
            trees[Path(fields.pop("worktree"))] = fields

    return trees


def under(row, path):
    return Path(row["cwd"]).expanduser().resolve().is_relative_to(path)


def workspace_rows(path):
    return [row for row in paseo("workspace", "ls", "--background") if under(row, path)]


def agent_rows(path, workspace):
    return [
        row
        for row in paseo("ls", "--global", "--all")
        if row["workspaceId"] == workspace or under(row, path)
    ]


def settled_agent(path, record):
    agents = agent_rows(path, record["workspace"])

    if len(agents) != 1:
        raise ValueError("adoption requires a single assignment agent")

    agent = agents[0]

    if (
        agent["id"] != record["agent"]
        or agent["workspaceId"] != record["workspace"]
        or agent["status"] not in ("idle", "closed")
        or agent["archivedAt"]
        or agent.get("lastUserMessageAt") is not None
        or not agent["updatedAt"]
        or (agent.get("backgroundWork") or {}).get("count")
    ):
        raise ValueError("adoption requires the original idle agent")

    return agent["updatedAt"]


def clean(path, ref, sha):
    tracked = git("ls-files", "--stage", cwd=path)
    admin = Path(git("rev-parse", "--absolute-git-dir", cwd=path))
    changes = git(
        "--no-optional-locks",
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=normal",
        "--ignored=matching",
        "--ignore-submodules=none",
        cwd=path,
    )

    return (
        git("symbolic-ref", "HEAD", cwd=path) == ref
        and git("rev-parse", "HEAD", cwd=path) == sha
        and all(
            change.startswith("!! ") and ignored_cache(path, change[3:])
            for change in changes.split("\0")
            if change
        )
        and not any(line.startswith("160000 ") for line in tracked.splitlines())
        and all(
            not (admin / name).exists()
            for name in (
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
                "sequencer",
                "BISECT_LOG",
            )
        )
    )


def native_worktree(path):
    marker = Path(
        git("rev-parse", "--path-format=absolute", "--git-path", "paseo/worktree.json", cwd=path)
    )

    if not marker.is_file():
        return False

    metadata = json.loads(marker.read_text())

    return (
        metadata.get("version") in (1, 2)
        and not metadata.get("worktreeManagerPluginId")
        and not metadata.get("untrustedSource")
        and not (metadata.get("changeRequestLookupTarget") or {}).get("changeRequestNumber")
    )


def identity(path):
    stat = Path(git("rev-parse", "--absolute-git-dir", cwd=path)).stat()
    return [stat.st_dev, stat.st_ino]
