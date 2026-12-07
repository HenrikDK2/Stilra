#!/usr/bin/env python3
"""Reclaim explicitly handed-off Paseo assignments after local integration."""

import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys

from agent_cleanup_state import (
    agent_rows,
    ancestor,
    clean,
    git,
    identity,
    native_worktree,
    oid,
    paseo,
    settled_agent,
    under,
    workspace_rows,
    worktrees,
)


HANDOFF = "refs/handoffs/"
RECORD = "refs/stilra/assignments/"
MAIN = "refs/heads/main"


def load(ref):
    return json.loads(git("cat-file", "blob", ref))


def save(ref, record):
    blob = git("hash-object", "-w", "--stdin", data=json.dumps(record))
    git("update-ref", ref, blob)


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


def register(branch, sha, evidence=None):
    path = Path(git("rev-parse", "--show-toplevel")).resolve()

    if (
        path == next(iter(worktrees()))
        or not assignment_branch(branch)
        or not native_worktree(path)
    ):
        return False

    rows = workspace_rows(path)

    if len(rows) != 1 or rows[0]["isolation"] != "worktree" or Path(rows[0]["cwd"]) != path:
        return False

    workspace = rows[0]["workspaceId"]
    agents = agent_rows(path, workspace)

    if len(agents) != 1:
        return False

    agent = agents[0]

    if (
        agent["workspaceId"] != workspace
        or agent["archivedAt"]
        or agent["id"] != os.environ.get("PASEO_AGENT_ID", agent["id"])
        or workspace != os.environ.get("PASEO_WORKSPACE_ID", workspace)
    ):
        return False

    save(
        RECORD + branch,
        {
            "workspace": workspace,
            "agent": agent["id"],
            "generation": agent.get("lastUserMessageAt"),
            "path": str(path),
            "identity": identity(path),
            "sha": sha,
            "evidence": evidence,
            "tested": None,
            "archiving": False,
            "done": False,
        },
    )

    return True


def verify(branch, sha, tested):
    pending = HANDOFF + branch

    if oid(pending) != sha or not ancestor(sha, tested) or not ancestor(tested, MAIN):
        raise ValueError("handoff SHA or verified main ancestry changed")

    ref = RECORD + branch

    if oid(ref):
        record = load(ref)

        if record["sha"] == sha and record["evidence"] is None and not record["archiving"]:
            record["tested"] = tested
            save(ref, record)

    git("update-ref", "-d", pending, sha)


def adopt(branch, sha):
    ref = RECORD + branch
    record = load(ref)
    tested = record["tested"] if record["evidence"] is None else sha

    if (
        record["sha"] != sha
        or oid("refs/heads/" + branch) != sha
        or oid(HANDOFF + branch)
        or not tested
        or not ancestor(sha, tested)
        or not ancestor(tested, MAIN)
        or record["generation"] is not None
        or record.get("cancelled")
        or record["archiving"]
    ):
        raise ValueError("adoption requires a verified assignment with missing prompt history")

    record["settled"] = settled_agent(Path(record["path"]), record)
    save(ref, record)


def cleanup(ref, record):
    branch = ref.removeprefix(RECORD)
    target = "refs/heads/" + branch
    path, sha, workspace = Path(record["path"]), record["sha"], record["workspace"]
    trees = worktrees()
    current = Path(git("rev-parse", "--show-toplevel")).resolve()

    if (
        not assignment_branch(branch)
        or path in (current, next(iter(trees)))
        or path.resolve() != path
        or workspace == os.environ.get("PASEO_WORKSPACE_ID")
    ):
        return

    tested = record["tested"] if record["evidence"] is None else sha

    if (
        not tested
        or (record["generation"] is None and not record.get("settled"))
        or oid(HANDOFF + branch)
        or git("for-each-ref", "--format=%(upstream)", target)
    ):
        return

    main = oid(MAIN)

    if not main or not ancestor(sha, tested) or not ancestor(tested, main):
        return

    tip = oid(target)

    if tip != sha and (tip is not None or not record["archiving"]):
        return

    if any(entry.get("branch") == target and tree != path for tree, entry in trees.items()):
        return

    if path in trees:
        entry = trees[path]

        if entry.get("branch") != target or entry.get("HEAD") != sha:
            return

        # A lock or prunable entry requires inspection, even after an interrupted archive.
        if (
            "locked" in entry
            or "prunable" in entry
            or identity(path) != record["identity"]
            or not clean(path, target, sha)
        ):
            return
    elif os.path.lexists(path):
        return

    rows = workspace_rows(path)
    agents = agent_rows(path, workspace)

    if len(agents) != 1:
        return

    agent = agents[0]

    if (
        agent["id"] != record["agent"]
        or agent["workspaceId"] != workspace
        or agent.get("lastUserMessageAt") != record["generation"]
    ):
        return

    if rows:
        if (
            len(rows) != 1
            or rows[0]["workspaceId"] != workspace
            or Path(rows[0]["cwd"]) != path
            or rows[0]["isolation"] != "worktree"
            or path not in trees
            or not native_worktree(path)
            or any(
                row["workspaceId"] == workspace or under(row, path)
                for row in paseo("terminal", "ls", "--all")
            )
        ):
            return

        if (
            identity(path) != record["identity"]
            or not clean(path, target, sha)
            or oid(target) != sha
        ):
            return

        if workspace_rows(path) != rows:
            return

        latest = agent_rows(path, workspace)

        if len(latest) != 1 or (
            latest[0]["id"] != agent["id"]
            or latest[0]["workspaceId"] != workspace
            or latest[0].get("lastUserMessageAt") != record["generation"]
            or (record.get("settled") and latest[0]["updatedAt"] != record["settled"])
            or latest[0]["archivedAt"]
            or latest[0]["status"] not in ("idle", "closed")
            or (latest[0].get("backgroundWork") or {}).get("count")
        ):
            return

        if not record["archiving"]:
            record["archiving"] = True
            save(ref, record)

        snapshot = paseo("agent", "inspect", agent["id"])

        if (
            snapshot["Id"] != agent["id"]
            or snapshot["Status"] != latest[0]["status"]
            or snapshot["Archived"]
            or snapshot["PendingPermissions"]
            or snapshot["UpdatedAt"] != latest[0]["updatedAt"]
        ):
            return

        result = paseo("workspace", "archive", workspace)

        if result["workspaceId"] != workspace or result["status"] != "archived":
            raise ValueError("unexpected workspace archive response")
    elif not record["archiving"] or not agent["archivedAt"]:
        return

    remaining = agent_rows(path, workspace)

    if (
        workspace_rows(path)
        or len(remaining) != 1
        or (
            remaining[0]["id"] != record["agent"]
            or not remaining[0]["archivedAt"]
            or remaining[0].get("lastUserMessageAt") != record["generation"]
        )
    ):
        return

    if path in worktrees():
        if identity(path) != record["identity"] or not clean(path, target, sha):
            return

        git("worktree", "remove", "--", str(path))

    trees = worktrees()

    if (
        os.path.lexists(path)
        or path in trees
        or any(entry.get("branch") == target for entry in trees.values())
    ):
        return

    if workspace_rows(path):
        return

    if oid(target) is not None:
        git(
            "update-ref",
            "--stdin",
            data=(f"verify {MAIN} {main}\nverify {HANDOFF + branch}\ndelete {target} {sha}\n"),
        )

    if oid(target) is None and not workspace_rows(path):
        record["done"] = True
        save(ref, record)
        print(f"Cleaned assignment {branch}")


def sweep():
    for ref in git("for-each-ref", "--format=%(refname)", RECORD).splitlines():
        try:
            record = load(ref)

            if not record["done"] and not record.get("cancelled"):
                cleanup(ref, record)
        except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
            print(f"Cleanup deferred for {ref.removeprefix(RECORD)}: {error}", file=sys.stderr)


def main(command, *args):
    common = git("rev-parse", "--path-format=absolute", "--git-common-dir")

    with open(Path(common) / "stilra-assignment.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)

        if command in ("ready", "review"):
            branch, sha = git("symbolic-ref", "--short", "HEAD"), git("rev-parse", "HEAD")

            if command == "ready":
                ref = RECORD + branch

                if oid(ref):
                    prior = load(ref)
                    prior["cancelled"] = True
                    save(ref, prior)

                git("update-ref", HANDOFF + branch, sha)

                try:
                    if not register(branch, sha):
                        print("Cleanup registration skipped for this checkout", file=sys.stderr)
                except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
                    print(f"Cleanup registration deferred: {error}", file=sys.stderr)

                print(f"Merge ready. {sha}")
            else:
                evidence = Path(args[0]).read_text().strip()

                if not evidence or oid(HANDOFF + branch) or not register(branch, sha, evidence):
                    raise ValueError("review requires evidence and a single managed assignment")

                print(f"Review ready. {RECORD + branch}")
        elif command == "verified":
            branch, sha, tested = args
            verify(
                branch,
                git("rev-parse", "--verify", sha + "^{commit}"),
                git("rev-parse", "--verify", tested + "^{commit}"),
            )
            sweep()
        elif command == "sweep":
            sweep()
        elif command == "adopt":
            branch, sha = args
            adopt(branch, git("rev-parse", "--verify", sha + "^{commit}"))
            sweep()
        else:
            raise ValueError(f"unknown command {command}")


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Assignment cleanup: {error}")
