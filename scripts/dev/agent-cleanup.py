#!/usr/bin/env python3
"""Reclaim explicitly handed-off Paseo assignments after local integration."""

from dataclasses import replace
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys

from agent_lead_message import deliver
from agent_session_review import record_reviews

from agent_cleanup_state import (
    DEFERRED,
    HANDOFF,
    MAIN,
    RECORD,
    ancestor,
    assignment_branch,
    candidate,
    git,
    identity,
    idle,
    inventory,
    live_agent_rows,
    native_worktree,
    oid,
    paseo,
    preserve,
    require,
    retained_paths,
    settled_agent,
    under,
    workspace_rows,
    worktrees,
)


def load(ref):
    return json.loads(git("cat-file", "blob", ref))


def save(ref, record):
    blob = git("hash-object", "-w", "--stdin", data=json.dumps(record))
    git("update-ref", ref, blob)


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
    agents = live_agent_rows(path, workspace)

    if len(agents) != 1:
        return False

    agent = agents[0]

    if (
        agent["workspaceId"] != workspace
        or not under(agent, path)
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
            "settled": agent["updatedAt"]
            if agent.get("lastUserMessageAt") is None and idle(agent)
            else None,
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


def cleanup(ref, record, snapshot, storage):
    branch = ref.removeprefix(RECORD)
    path, workspace, sha = Path(record["path"]), record["workspace"], record["sha"]
    target = "refs/heads/" + branch
    require(
        candidate(branch, record, inventory()) == snapshot, "assignment changed since selection"
    )

    if snapshot.retained:
        preserve(snapshot.retained, path, storage, branch)
        require(
            candidate(branch, record, inventory()) == replace(snapshot, retained=[]),
            "assignment changed during artifact preservation",
        )

    if snapshot.workspace_active:
        if not record["archiving"]:
            record["archiving"] = True
            save(ref, record)

        result = paseo("workspace", "archive", workspace)
        require(
            result["workspaceId"] == workspace and result["status"] == "archived",
            "unexpected workspace archive response",
        )

    archived = candidate(branch, record, inventory())
    require(
        not archived.workspace_active and archived.agent["archivedAt"] and not archived.retained,
        "archive unconfirmed or artifacts appeared",
    )

    if path in worktrees():
        git("worktree", "remove", "--", str(path))

    require(
        not os.path.lexists(path)
        and not workspace_rows(path, workspace)
        and not any(
            tree == path or entry.get("branch") == target for tree, entry in worktrees().items()
        ),
        "worktree or workspace still present",
    )

    if oid(target) is not None:
        git(
            "update-ref",
            "--stdin",
            data=(
                f"verify {MAIN} {snapshot.main}\nverify {HANDOFF + branch}\ndelete {target} {sha}\n"
            ),
        )

    require(oid(target) is None, "branch still present")
    record["done"] = True
    save(ref, record)
    print(f"Cleaned assignment {branch}")


def sweep(command, common):
    storage = Path(common) / "stilra-assignment-artifacts"
    records = pending_records()

    if command != "list" and not records:
        return

    try:
        data = inventory()
    except DEFERRED as error:
        if command != "sweep":
            raise

        print(f"Cleanup inventory unavailable: {error}", file=sys.stderr)
        return

    eligible = []

    for ref, record in records.items():
        branch = ref.removeprefix(RECORD)

        try:
            snapshot = candidate(branch, record, data)
            retained = snapshot.retained

            if retained:
                retained_paths(retained, storage)

            if command == "list":
                sources = ", ".join(
                    sorted(str(path.relative_to(record["path"])) for path in retained)
                )
                reason = f"; apply will retain {sources} in {storage}" if retained else ""
                print(f"Eligible {branch}{reason}")
            elif command == "apply" or not retained:
                eligible.append((ref, record, snapshot))
        except DEFERRED as error:
            if command != "sweep":
                print(f"Held {branch}: {error}")

    if command == "list":
        legacy(data, records, git("for-each-ref", "--format=%(refname)", HANDOFF).splitlines())

    for ref, record, snapshot in eligible:
        try:
            cleanup(ref, record, snapshot, storage)
        except DEFERRED as error:
            print(f"Cleanup deferred for {ref.removeprefix(RECORD)}: {error}", file=sys.stderr)


def pending_records():
    records = {}

    for ref in git("for-each-ref", "--format=%(refname)", RECORD).splitlines():
        try:
            record = load(ref)

            if not record["done"]:
                records[ref] = record
        except DEFERRED as error:
            print(
                f"Held {ref.removeprefix(RECORD)}: unreadable assignment record: {error}",
                file=sys.stderr,
            )

    return records


def legacy(data, records, pending):
    registered = {(record["path"], record["workspace"]) for record in records.values()}
    shown = set()

    for row in data.workspaces:
        path = Path(row["cwd"])

        if (
            path not in data.trees
            or row["isolation"] != "worktree"
            or (str(path), row["workspaceId"]) in registered
        ):
            continue

        branch = data.trees[path].get("branch", "").removeprefix("refs/heads/")
        shown.add(branch)
        print(
            f"Held {branch or path} ({row['workspaceId']}): no matching final handoff record; "
            "confirm ownership and completion, then register a fresh handoff from that checkout"
        )

    for ref in pending:
        branch = ref.removeprefix(HANDOFF)

        if branch not in shown and RECORD + branch not in records:
            print(
                f"Held {branch}: pending handoff without a cleanup record; "
                "register a fresh handoff if the checkout remains"
            )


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

                return f"Merge ready. {sha}"
            else:
                evidence = Path(args[0]).read_text().strip()

                if not evidence or oid(HANDOFF + branch) or not register(branch, sha, evidence):
                    raise ValueError("review requires evidence and a single managed assignment")

                return f"Review ready. {RECORD + branch}"
        elif command == "session-review":
            branch, sha, evidence = args
            ref = RECORD + branch
            record = load(ref)
            record_reviews(record, git("rev-parse", "--verify", sha + "^{commit}"), evidence)
            save(ref, record)
        elif command == "verified":
            branch, sha, tested = args
            verify(
                branch,
                git("rev-parse", "--verify", sha + "^{commit}"),
                git("rev-parse", "--verify", tested + "^{commit}"),
            )
            sweep("sweep", common)
        elif command == "verified-batch":
            tested, *pairs = args

            for branch, sha in zip(pairs[::2], pairs[1::2], strict=True):
                if oid(HANDOFF + branch) == sha and ancestor(sha, tested):
                    verify(branch, sha, tested)
                else:
                    print(
                        f"Handoff held for {branch}: ref changed or SHA was outside the tested tip",
                        file=sys.stderr,
                    )

            sweep("sweep", common)
        elif command in ("sweep", "list", "apply"):
            sweep(command, common)
        elif command == "adopt":
            branch, sha = args
            adopt(branch, git("rev-parse", "--verify", sha + "^{commit}"))
            sweep("sweep", common)
        else:
            raise ValueError(f"unknown command {command}")


if __name__ == "__main__":
    try:
        line = main(*sys.argv[1:])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        sys.exit(f"Assignment cleanup: {error}")

    # Deliver after releasing the assignment lock; delivery never blocks the handoff.
    if line:
        print(line, flush=True)
        deliver(line)
