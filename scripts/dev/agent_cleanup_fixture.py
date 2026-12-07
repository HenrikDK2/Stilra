"""Private mock agents, workspace assertions and session reviews for cleanup tests."""

import json
import os
import subprocess
from pathlib import Path


def command(*args, cwd=None, check=True):
    result = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=160)

    if check and result.returncode:
        raise RuntimeError(f"{cwd} {args}: {result.stdout}\n{result.stderr}")

    return result


def pase(*args, cwd=None):
    return json.loads(command(os.environ["PASEO_CLI"], *args, "--json", cwd=cwd).stdout)


def fixture(repo, project, name, prompt="Finish review", wait=True):
    workspace = pase(
        "workspace",
        "create",
        "--project",
        project,
        "--isolation",
        "worktree",
        "--mode",
        "branch-off",
        "--new-branch",
        f"test/{name}",
        "--base",
        "refs/heads/main",
        cwd=repo,
    )
    path = Path(workspace["cwd"])
    workspace_id = workspace["workspaceId"]

    if name in ("completed", "retry", "adopt-review"):
        start_agent(workspace_id, path, "Archived predecessor")
        (previous,) = [row for row in pase("ls", cwd=path) if row["workspaceId"] == workspace_id]
        pase("agent", "archive", previous["id"], cwd=path)

    start_agent(workspace_id, path, prompt, wait=wait)

    return workspace_id, path


def start_agent(workspace_id, path, prompt, *, wait=True):
    args = () if wait else ("--no-wait",)
    pase(
        "run",
        "--workspace",
        workspace_id,
        "--provider",
        "mock/e2e-fast-stream",
        *args,
        prompt,
        cwd=path,
    )


def assert_state(repo, workspace, path, branch, *, present):
    rows = pase("workspace", "ls", "--background", cwd=repo)
    tree = command("git", "worktree", "list", "--porcelain", cwd=repo).stdout
    ref = command("git", "show-ref", "--verify", f"refs/heads/test/{branch}", cwd=repo, check=False)
    assert any(row["workspaceId"] == workspace for row in rows) == present, workspace
    assert path.exists() == present, path
    assert (f"worktree {path}\n" in tree) == present, tree
    assert (ref.returncode == 0) == present, ref


def review_sessions(repo, workspace, name, sha, outstanding=()):
    rows = pase("ls", "--global", "--all", cwd=repo)
    report = repo.parent / "findings.json"
    notes = {
        row["id"]: {
            "turn": 1,
            "finding": "Mock session completed",
            "outstanding": list(outstanding),
            "action": "Keep the mock fixture",
        }
        for row in rows
        if row["workspaceId"] == workspace
    }
    report.write_text(json.dumps(notes))
    command("just", "session-review", "test/" + name, sha, str(report), cwd=repo)
