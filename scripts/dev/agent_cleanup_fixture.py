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


def assert_lead_delivery(private):
    """Handoff lines reach the parent agent through the Paseo CLI, never by session name."""
    from agent_lead_message import deliver

    calls = private / "paseo-calls"
    stub = private / "paseo-stub"
    stub.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        f"open({str(calls)!r}, 'a').write(json.dumps(sys.argv[1:]) + '\\n')\n"
        "parent = os.environ.get('STUB_PARENT')\n"
        "print(json.dumps({'ParentAgentId': parent} if sys.argv[1] == 'inspect' else {}))\n"
    )
    stub.chmod(0o755)
    saved = {key: os.environ.get(key) for key in ("PASEO_CLI", "PASEO_AGENT_ID", "STUB_PARENT")}
    os.environ.update(PASEO_CLI=str(stub), PASEO_AGENT_ID="worker", STUB_PARENT="lead")

    try:
        deliver("Merge ready. abc")
        del os.environ["STUB_PARENT"]
        deliver("Merge ready. def")
        sent = [json.loads(line) for line in calls.read_text().splitlines()]
        assert [call[:2] for call in sent] == [
            ["inspect", "worker"],
            ["send", "lead"],
            ["inspect", "worker"],
        ], sent
        assert sent[1][2:7] == ["--prompt", "Merge ready. abc", "--behavior", "queue", "--no-wait"]
    finally:
        for key, value in saved.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def assert_helper_ownership(private):
    """A reviewer the owner started keeps the assignment managed; an unrelated agent does not."""
    repo = private / "project"
    project = pase("project", "ls", cwd=repo)[0]["projectId"]
    saved = os.environ.get("PASEO_AGENT_ID")

    try:
        for name, started_by_owner in (("helper", True), ("stranger", False)):
            workspace, path = fixture(repo, project, name)
            (owner,) = [row for row in pase("ls", cwd=path) if row["workspaceId"] == workspace]
            os.environ.pop("PASEO_AGENT_ID", None)

            if started_by_owner:
                os.environ["PASEO_AGENT_ID"] = owner["id"]

            start_agent(workspace, path, "Review the change")
            os.environ["PASEO_AGENT_ID"] = owner["id"]
            command("just", "handoff-ready", cwd=path)
            os.environ.pop("PASEO_AGENT_ID")
            ref = f"refs/stilra/assignments/test/{name}"
            registered = command("git", "cat-file", "-e", ref, cwd=repo, check=False)
            assert (registered.returncode == 0) == started_by_owner, name

            if started_by_owner:
                sha = command("git", "rev-parse", "HEAD", cwd=path).stdout.strip()
                review_sessions(repo, workspace, name, sha)
                command("just", "handoff-verified", f"test/{name}", sha, sha, cwd=repo)
                assert_state(repo, workspace, path, name, present=False)
    finally:
        os.environ.pop("PASEO_AGENT_ID", None)

        if saved is not None:
            os.environ["PASEO_AGENT_ID"] = saved
