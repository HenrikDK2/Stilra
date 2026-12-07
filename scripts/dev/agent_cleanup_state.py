"""Read Git checkout identity and native Paseo workspace inventory."""

from dataclasses import dataclass
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from agent_cleanup_cache import unknown_ignored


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


def related(rows, path, workspace):
    return [
        row for row in rows if (workspace and row["workspaceId"] == workspace) or under(row, path)
    ]


def workspace_rows(path, workspace=None):
    return related(paseo("workspace", "ls", "--background"), path, workspace)


def live_agents(rows):
    return [row for row in rows if not row["archivedAt"]]


def live_agent_rows(path, workspace):
    return live_agents(related(paseo("ls", "--global", "--all"), path, workspace))


def owner_row(rows, owner):
    """The assignment owner among live agents, or None.

    Other live agents may share the workspace only when the owner started them, such as an
    independent reviewer; session review covers them and workspace archive closes them.
    """
    live = live_agents(rows)
    owned = [row for row in live if row["id"] == owner]

    if len(owned) != 1 or any(
        paseo("inspect", row["id"]).get("ParentAgentId") != owner
        for row in live
        if row["id"] != owner
    ):
        return None

    return owned[0]


def idle(agent):
    return (
        not agent["archivedAt"]
        and agent["status"] in ("idle", "closed")
        and agent["updatedAt"]
        and not (agent.get("backgroundWork") or {}).get("count")
    )


def confirm_idle(agent):
    snapshot = paseo("agent", "inspect", agent["id"])

    if (
        not idle(agent)
        or snapshot["Id"] != agent["id"]
        or snapshot["Status"] != agent["status"]
        or snapshot["Archived"]
        or snapshot["PendingPermissions"]
        or snapshot["UpdatedAt"] != agent["updatedAt"]
    ):
        raise ValueError("agent is active, has pending permissions, or changed during inspection")


def artifacts(path, ref, sha):
    tracked = git("ls-files", "-v", "--stage", "-z", cwd=path)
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

    if not (
        git("symbolic-ref", "HEAD", cwd=path) == ref
        and git("rev-parse", "HEAD", cwd=path) == sha
        and all(
            item.startswith("H ") and not item.startswith("H 160000 ")
            for item in filter(None, tracked.split("\0"))
        )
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
    ):
        raise ValueError(
            "checkout identity changed, has hidden index entries or submodules, "
            "or has a Git operation in progress"
        )

    ignored = []

    for change in filter(None, changes.split("\0")):
        if not change.startswith("!! "):
            raise ValueError("checkout has tracked changes or untracked files")

        name = change[3:]

        ignored.extend(unknown_ignored(path, name))

    return ignored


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


HANDOFF = "refs/handoffs/"
RECORD = "refs/stilra/assignments/"
MAIN = "refs/heads/main"
DEFERRED = (OSError, ValueError, KeyError, subprocess.SubprocessError)


def assignment_branch(branch):
    return branch.split("/")[0] not in {
        "main",
        "master",
        "trunk",
        "develop",
        "release",
        "releases",
        "stable",
        "production",
    }


def checked_tree(path, target, record, trees):
    entry = trees.get(path)

    if not entry:
        require(not os.path.lexists(path), "path exists outside Git worktree inventory")
        return []

    require(entry.get("branch") == target and entry["HEAD"] == record["sha"], "checkout moved")
    require("locked" not in entry and "prunable" not in entry, "worktree is locked or prunable")
    require(identity(path) == record["identity"], "worktree was replaced")

    return artifacts(path, target, record["sha"])


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


@dataclass(frozen=True)
class Inventory:
    trees: dict[Path, dict]
    workspaces: list[dict]
    agents: list[dict]
    terminals: list[dict]


@dataclass(frozen=True)
class Candidate:
    main: str
    agent: dict
    workspace_active: bool
    retained: list[Path]


def candidate(branch, record, snapshot):
    target = "refs/heads/" + branch
    path, sha, workspace = Path(record["path"]), record["sha"], record["workspace"]
    trees = snapshot.trees
    current = Path(git("rev-parse", "--show-toplevel")).resolve()
    require(
        assignment_branch(branch)
        and path not in (current, next(iter(trees)))
        and path.resolve() == path
        and workspace != os.environ.get("PASEO_WORKSPACE_ID"),
        "current, protected, or relocated checkout",
    )
    require(
        not record.get("cancelled"), "handoff registration cancelled; create a fresh final handoff"
    )
    require(not oid(HANDOFF + branch), "pending handoff; verify its exact SHA after the gate")
    tested = record["tested"] if record["evidence"] is None else sha
    main = oid(MAIN)
    require(
        tested and main and ancestor(sha, tested) and ancestor(tested, main),
        "handoff lacks passing gate evidence on local main",
    )
    tip = oid(target)
    require(
        tip == sha or (tip is None and record["archiving"]), "branch tip changed or disappeared"
    )
    require(not git("for-each-ref", "--format=%(upstream)", target), "branch tracks an upstream")
    require(
        not any(tree != path and entry.get("branch") == target for tree, entry in trees.items()),
        "branch has another checkout",
    )
    retained = checked_tree(path, target, record, trees)

    matches = related(snapshot.workspaces, path, workspace)
    history = related(snapshot.agents, path, workspace)

    if matches:
        agent = owner_row(history, record["agent"])
    else:
        require(
            record["archiving"] and not live_agents(history),
            "workspace absent without archive confirmation",
        )
        agent = next((row for row in history if row["id"] == record["agent"]), None)

    require(agent, "assignment needs its owner; other live agents must be ones it started")
    require(
        agent["id"] == record["agent"] and agent["workspaceId"] == workspace and under(agent, path),
        "client agent identity changed",
    )
    require(
        agent.get("lastUserMessageAt") == record["generation"],
        "agent received a follow-up; create a fresh final handoff",
    )
    require(
        not related(snapshot.terminals, path, workspace),
        "client terminal still open; close it first",
    )

    if not matches:
        require(agent["archivedAt"], "workspace absent without archive confirmation")
        return Candidate(main, agent, workspace_active=False, retained=retained)

    require(
        len(matches) == 1
        and matches[0]["workspaceId"] == workspace
        and Path(matches[0]["cwd"]) == path
        and matches[0]["isolation"] == "worktree",
        "workspace is shared, moved, or no longer a managed worktree",
    )
    require(path in trees and native_worktree(path), "native Paseo worktree identity missing")
    require(idle(agent), f"agent is {agent['status']}, archived, or has background work")

    if record["generation"] is None:
        # Agent-prompted workers have no user prompt history and are busy when they hand off.
        # A session review records the idle activity the lead read, which confirms completion,
        # including follow-up turns after the handoff, so it supersedes the handoff stamp.
        review = record.get("sessionReviews", {}).get(agent["id"], {})
        settled = review.get("activity") or record.get("settled")
        require(
            settled,
            f"missing prompt history; run just session-review {branch} {sha} <findings.json>",
        )
        require(
            agent["updatedAt"] == settled,
            "agent activity changed since completion was confirmed",
        )

    confirm_idle(agent)

    reviews = record.get("sessionReviews", {})
    require(
        all(reviews.get(row["id"], {}).get("activity") == row["updatedAt"] for row in history),
        f"session review missing or stale; run just session-review {branch} {sha} <findings.json>",
    )
    require(
        all(reviews[row["id"]].get("outstanding") == [] for row in history),
        "session review has outstanding or unassessed work; resolve it and update the review",
    )

    return Candidate(main, agent, workspace_active=True, retained=retained)


def inventory():
    return Inventory(
        trees=worktrees(),
        workspaces=paseo("workspace", "ls", "--background"),
        agents=paseo("ls", "--global", "--all"),
        terminals=paseo("terminal", "ls", "--all"),
    )


def retained_paths(paths, storage):
    device = storage.parent.stat().st_dev
    require(
        not storage.is_symlink()
        and (not storage.exists() or (storage.is_dir() and storage.stat().st_dev == device)),
        f"artifact storage is redirected or on a different device: {storage}",
    )

    for path in paths:
        require(
            path.lstat().st_dev == device,
            f"artifact needs manual relocation across devices: {path}",
        )


def preserve(paths, root, storage, branch):
    retained_paths(paths, storage)
    storage.mkdir(mode=0o700, exist_ok=True)
    destination = Path(tempfile.mkdtemp(prefix=branch.replace("/", "-") + "-", dir=storage))
    print(f"Retaining assignment artifacts in {destination}", flush=True)

    for path in paths:
        output = destination / path.relative_to(root)
        output.parent.mkdir(parents=True, exist_ok=True)
        path.rename(output)
