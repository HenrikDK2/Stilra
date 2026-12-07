#!/usr/bin/env python3
"""Exercise the cleanup lifecycle with a private Paseo daemon and Git project."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


SOURCE = Path(__file__).resolve().parents[2]


def command(*args, cwd=None, check=True):
    result = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=160)

    if check and result.returncode:
        raise RuntimeError(f"{cwd} {args}: {result.stdout}\n{result.stderr}")

    return result


def pase(*args, cwd=None):
    return json.loads(command("paseo", *args, "--json", cwd=cwd).stdout)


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
    args = () if wait else ("--no-wait",)
    pase(
        "run",
        "--workspace",
        workspace["workspaceId"],
        "--provider",
        "mock/e2e-fast-stream",
        *args,
        prompt,
        cwd=path,
    )

    return workspace["workspaceId"], path


def assert_state(repo, workspace, path, branch, *, present):
    rows = pase("workspace", "ls", "--background", cwd=repo)
    tree = command("git", "worktree", "list", "--porcelain", cwd=repo).stdout
    ref = command("git", "show-ref", "--verify", f"refs/heads/test/{branch}", cwd=repo, check=False)
    assert any(row["workspaceId"] == workspace for row in rows) == present, workspace
    assert path.exists() == present, path
    assert (f"worktree {path}\n" in tree) == present, tree
    assert (ref.returncode == 0) == present, ref


def exercise(private):
    repo = private / "project"
    command("git", "init", "-q", "-b", "main", str(repo))

    for key, value in (("user.name", "Cleanup Test"), ("user.email", "cleanup@example.invalid")):
        command("git", "config", key, value, cwd=repo)

    for file in (
        ".justfile",
        "scripts/dev/agent-cleanup.py",
        "scripts/dev/agent_cleanup_state.py",
        "scripts/dev/start.py",
    ):
        dest = repo / file
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / file, dest)

    (repo / ".gitignore").write_text("/.target/\n")
    command("git", "add", ".", cwd=repo)
    command("git", "commit", "-qm", "Fixture", cwd=repo)
    project = pase("project", "create", str(repo), cwd=repo)["projectId"]
    evidence = private / "review.txt"
    evidence.write_text("Review verdict and retained evidence.\n")

    completed, path = fixture(repo, project, "completed")
    (path / ".target").mkdir()
    (path / ".target" / ".seed-head").touch()
    (path / "change").write_text("Integrated work")
    command("git", "add", "change", cwd=path)
    command("git", "commit", "-qm", "Complete assignment", cwd=path)
    sha = command("git", "rev-parse", "HEAD", cwd=path).stdout.strip()
    command("just", "handoff-ready", cwd=path)
    command("git", "merge", "--ff-only", "test/completed", cwd=repo)

    fixtures = {}

    for name in ("review", "dirty", "unmerged", "paused", "active", "retry"):
        workspace, checkout = fixtures[name] = fixture(repo, project, name)

        if name == "unmerged":
            command("git", "commit", "-qm", "Unmerged work", "--allow-empty", cwd=checkout)

        if name == "paused":
            command("just", "handoff-ready", cwd=checkout)
            continue

        if name == "active":
            agent = next(
                row for row in pase("ls", "--global", cwd=repo) if row["workspaceId"] == workspace
            )
            pase(
                "send",
                agent["id"],
                "--no-wait",
                "Hold a running shell tool call for 120000ms",
                cwd=checkout,
            )
            assert pase("agent", "inspect", agent["id"], cwd=repo)["Status"] == "running"

        command("just", "handoff-review", str(evidence), cwd=checkout)

        if name == "dirty":
            (checkout / ".target").mkdir()
            (checkout / ".target" / "pending-artifact").write_text("Keep pending evidence")

    # Lose the archive acknowledgment after the real daemon archives the worktree.
    real_paseo = shutil.which("paseo")
    wrapper = private / "paseo"
    wrapper.write_text(
        "#!/bin/sh\n"
        f'if [ "$1 $2 $3" = "workspace archive {fixtures["retry"][0]}" ]; then\n'
        f'  "{real_paseo}" "$@" && exit 42\n'
        "fi\n"
        f'exec "{real_paseo}" "$@"\n'
    )
    wrapper.chmod(0o700)
    old_path = os.environ["PATH"]
    os.environ["PATH"] = f"{private}:{old_path}"

    try:
        output = command("just", "handoff-verified", "test/completed", sha, sha, cwd=repo)
        assert "Cleaned assignment test/completed" in output.stdout, output
        assert "Cleanup deferred for test/retry" in output.stderr, output
    finally:
        os.environ["PATH"] = old_path

    assert_state(repo, completed, path, "completed", present=False)
    assert command("git", "show-ref", "--verify", "refs/heads/test/retry", cwd=repo).returncode == 0

    with ThreadPoolExecutor(max_workers=2) as workers:
        sweeps = list(workers.map(lambda _: command("just", "start", cwd=repo), range(2)))

    assert sum("Cleaned assignment test/retry" in sweep.stdout for sweep in sweeps) == 1, sweeps

    for name, (workspace, checkout) in fixtures.items():
        assert_state(repo, workspace, checkout, name, present=name not in ("review", "retry"))

    assert (
        evidence.read_text().strip()
        in json.loads(
            command(
                "git",
                "cat-file",
                "-p",
                "refs/stilra/assignments/test/review",
                cwd=repo,
            ).stdout
        )["evidence"]
    )
    assert "Cleaned assignment" not in command("just", "start", cwd=repo).stdout


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="stilra-cleanup-") as directory:
        private = Path(directory)
        os.environ.pop("PASEO_HOST", None)
        os.environ.pop("PASEO_AGENT_ID", None)
        os.environ.pop("PASEO_WORKSPACE_ID", None)
        os.environ["PASEO_HOME"] = str(private / "daemon")
        os.environ["PASEO_NODE_ENV"] = "development"
        command("paseo", "daemon", "config", "set", "daemon.listen", str(private / "paseo.sock"))
        command("paseo", "daemon", "config", "set", "daemon.relay.enabled", "false")
        try:
            command("paseo", "start", "--timeout", "25")
            exercise(private)
        finally:
            command("paseo", "daemon", "stop")
        print("Assignment cleanup integration passed")
