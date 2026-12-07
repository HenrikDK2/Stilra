#!/usr/bin/env python3
"""Exercise the cleanup lifecycle with a private Paseo daemon and Git project."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
import runpy
from pathlib import Path
import shutil
import tempfile

from agent_cleanup_fixture import (
    assert_helper_ownership,
    assert_lead_delivery,
    assert_state,
    command,
    fixture,
    pase,
    review_sessions,
)


SOURCE = Path(__file__).resolve().parents[2]


def exercise(private):
    digest = runpy.run_path(str(SOURCE / "scripts/dev/session-digest.py"))
    review_leads, failure_cause = digest["review_leads"], digest["failure_cause"]
    gap = {"type": "assistant_message", "text": "Not covered: restart with explicit config"}
    ready = {"type": "assistant_message", "text": "Merge ready"}
    assert review_leads([gap, gap, ready]) == [(gap["text"], 2)]
    hook = (
        'PreToolUse:Bash hook error: [python3 "scripts/hooks/token-guard.py"]: Blocked: sleep. Use'
    )
    assert failure_cause({"content": hook}) == "token-guard: sleep"
    assert failure_cause(None) == "command exit"
    repo = private / "project"
    command("git", "init", "-q", "-b", "main", str(repo))

    for key, value in (("user.name", "Cleanup Test"), ("user.email", "cleanup@example.invalid")):
        command("git", "config", key, value, cwd=repo)

    for file in (
        ".justfile",
        ".ruff.toml",
        "scripts/dev/agent-cleanup.py",
        "scripts/dev/agent_cleanup_cache.py",
        "scripts/dev/agent_cleanup_state.py",
        "scripts/dev/agent_lead_message.py",
        "scripts/dev/agent_session_review.py",
        "scripts/dev/session-digest.py",
        "scripts/dev/lead-merge",
        "scripts/dev/start.py",
    ):
        dest = repo / file
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(SOURCE / file, dest)

    (repo / ".gitignore").write_text("/.target/\n/.ruff_cache/\n__pycache__/\n")
    (repo / "src").mkdir()
    (repo / "src/main.rs").write_text("fn main() {}\n")
    (repo / "Cargo.toml").write_text(
        '[package]\nname = "cleanup-fixture"\nversion = "0.1.0"\nedition = "2021"\n'
        '[profile.flow]\ninherits = "dev"\n'
    )
    command("cargo", "generate-lockfile", "--offline", cwd=repo)
    command("git", "add", ".", cwd=repo)
    command("git", "commit", "-qm", "Fixture", cwd=repo)
    project = pase("project", "create", str(repo), cwd=repo)["projectId"]
    evidence = private / "review.txt"
    evidence.write_text("Review verdict and retained evidence.\n")

    completed, path = fixture(repo, project, "completed")
    (path / ".target").mkdir()
    (path / ".target" / ".seed-head").touch()
    (path / ".target" / "tmp").mkdir()
    command(
        "cargo",
        "build",
        "--offline",
        "--locked",
        "--profile",
        "flow",
        "--target-dir",
        ".target",
        cwd=path,
    )
    command("ruff", "check", "scripts/dev/agent_cleanup_state.py", cwd=path)
    command("python3", "-m", "py_compile", "scripts/dev/start.py", cwd=path)
    assert (path / ".target/flow/cleanup-fixture").is_file()
    assert (path / ".ruff_cache").is_dir()
    assert (path / "scripts/dev/__pycache__").is_dir()
    (path / ".target/lint").mkdir()
    (path / ".target/lint/results.json").write_text("{}")
    (path / "change").write_text("Integrated work")
    command("git", "add", "change", cwd=path)
    command("git", "commit", "-qm", "Complete assignment", cwd=path)
    sha = command("git", "rev-parse", "HEAD", cwd=path).stdout.strip()
    command("just", "handoff-ready", cwd=path)

    fixtures = {}

    for name in (
        "review",
        "artifact",
        "dirty",
        "legacy",
        "terminal",
        "unmerged",
        "paused",
        "active",
        "retry",
    ):
        workspace, checkout = fixtures[name] = fixture(repo, project, name)

        if name == "legacy":
            continue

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

        if name == "terminal":
            pase("terminal", "create", "--workspace", workspace, cwd=checkout)

        if name == "dirty":
            (checkout / "untracked").touch()

        if name == "artifact":
            command(
                "cargo",
                "build",
                "--offline",
                "--locked",
                "--profile",
                "flow",
                "--target-dir",
                ".target",
                cwd=checkout,
            )
            (checkout / ".target/flow/review").mkdir(parents=True)
            (checkout / ".target/flow/review/capture.png").write_bytes(b"Pending review capture")

    # Lose the archive acknowledgment after the real daemon archives the worktree.
    review_sessions(repo, completed, "completed", sha)

    for name in ("review", "retry"):
        workspace, checkout = fixtures[name]
        review_sessions(
            repo, workspace, name, command("git", "rev-parse", "HEAD", cwd=checkout).stdout.strip()
        )

    real_paseo = os.environ["PASEO_CLI"]
    wrapper = private / "paseo"
    wrapper.write_text(
        "#!/bin/sh\n"
        f'if [ "$1 $2 $3" = "workspace archive {fixtures["retry"][0]}" ]; then\n'
        f'  "{real_paseo}" "$@" && exit 42\n'
        "fi\n"
        f'exec "{real_paseo}" "$@"\n'
    )
    wrapper.chmod(0o700)
    os.environ["PASEO_CLI"] = str(wrapper)
    nix = private / "nix"
    nix.write_text('#!/bin/sh\n[ "$*" = "develop -c just check" ] && [ -f "$0.pass" ]\n')
    nix.chmod(0o700)
    original_path = os.environ["PATH"]
    os.environ["PATH"] = f"{private}:{original_path}"

    try:
        merge = ("bash", "scripts/dev/lead-merge", "test/completed")
        pending = "refs/handoffs/test/completed"
        assert command(*merge, cwd=repo, check=False).returncode
        assert command("git", "rev-parse", pending, cwd=repo).stdout.strip() == sha
        assert_state(repo, completed, path, "completed", present=True)
        nix.with_suffix(".pass").touch()
        output = command(*merge, cwd=repo)
        assert "Cleaned assignment test/completed" in output.stdout, output
        log = Path(output.stdout.splitlines()[-1].split()[-1])
        assert "Cleanup deferred for test/retry" in log.read_text(), output
    finally:
        os.environ["PASEO_CLI"] = real_paseo
        os.environ["PATH"] = original_path

    assert_state(repo, completed, path, "completed", present=False)
    assert command("git", "show-ref", "--verify", "refs/heads/test/retry", cwd=repo).returncode == 0

    with ThreadPoolExecutor(max_workers=2) as workers:
        sweeps = list(workers.map(lambda _: command("just", "start", cwd=repo), range(2)))

    assert sum("Cleaned assignment test/retry" in sweep.stdout for sweep in sweeps) == 1, sweeps

    for name, (workspace, checkout) in fixtures.items():
        assert_state(repo, workspace, checkout, name, present=name not in ("review", "retry"))

    listing = command("just", "cleanup-list", cwd=repo).stdout
    assert "Held test/artifact: session review missing or stale" in listing, listing
    assert "Held test/dirty: checkout has tracked changes or untracked files" in listing, listing
    assert "Held test/terminal: client terminal still open" in listing, listing
    assert "Held test/legacy (" in listing and "no matching final handoff record" in listing, (
        listing
    )
    workspace, checkout = fixtures["artifact"]
    command("just", "cleanup-apply", cwd=repo)
    assert_state(repo, workspace, checkout, "artifact", present=True)
    digest = command("just", "session-digest", "test/artifact", cwd=repo).stdout
    assert "tool calls" in digest and len(digest) < 1800, digest
    tip = command("git", "rev-parse", "HEAD", cwd=checkout).stdout.strip()
    review_sessions(repo, workspace, "artifact", tip, ["Peer review pending"])
    command("just", "cleanup-apply", cwd=repo)
    assert_state(repo, workspace, checkout, "artifact", present=True)
    review_sessions(
        repo,
        workspace,
        "artifact",
        tip,
    )
    assert "Cleaned assignment test/artifact" in command("just", "cleanup-apply", cwd=repo).stdout
    assert_state(repo, workspace, checkout, "artifact", present=False)

    for name in ("active", "dirty", "legacy", "paused", "terminal", "unmerged"):
        assert_state(repo, *fixtures[name], name, present=True)

    storage = repo / ".git/stilra-assignment-artifacts"
    captures = list(storage.glob("*/.target/flow/review/capture.png"))
    assert len(captures) == 1 and captures[0].read_bytes() == b"Pending review capture"
    kept = [item for item in storage.rglob("*") if not item.is_dir()]
    assert kept == captures, f"Cargo output was retained with the capture: {kept}"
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


def exercise_adoption(private):
    repo = private / "project"
    project = pase("project", "ls", cwd=repo)[0]["projectId"]
    workspace, path = fixture(repo, project, "adopt")
    review, review_path = fixture(repo, project, "adopt-review")
    sha = command("git", "rev-parse", "HEAD", cwd=path).stdout.strip()
    real_paseo = os.environ["PASEO_CLI"]
    shim = private / "paseo-null-prompt"
    shim.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, subprocess, sys\n"
        f"cli = {real_paseo!r}\n"
        "args = sys.argv[1:]\n"
        "if args[:3] != ['ls', '--global', '--all']:\n"
        "    os.execv(cli, [cli, *args])\n"
        "rows = json.loads(subprocess.check_output([cli, *args]))\n"
        f"for row in rows:\n    if row['workspaceId'] == {workspace!r}:\n"
        "        row['lastUserMessageAt'] = None\n"
        f"    if row['workspaceId'] == {review!r}:\n"
        "        row.pop('lastUserMessageAt', None)\n"
        "print(json.dumps(rows))\n"
    )
    shim.chmod(0o700)
    os.environ["PASEO_CLI"] = str(shim)

    try:
        command("just", "handoff-ready", cwd=path)
        command("just", "handoff-review", str(private / "review.txt"), cwd=review_path)
        ref = "refs/stilra/assignments/test/adopt"
        record = json.loads(command("git", "cat-file", "blob", ref, cwd=repo).stdout)
        assert record["generation"] is None and record["sha"] == sha and record["settled"]
        review_sessions(repo, workspace, "adopt", sha)
        review_sessions(repo, review, "adopt-review", sha)
        command("just", "handoff-verified", "test/adopt", sha, sha, cwd=review_path)
        assert_state(repo, workspace, path, "adopt", present=False)
        record = json.loads(command("git", "cat-file", "blob", ref, cwd=repo).stdout)
        assert record["done"] and record["settled"]

        assert_state(repo, review, review_path, "adopt-review", present=True)
        agent = next(
            row for row in pase("ls", "--global", cwd=repo) if row["workspaceId"] == review
        )
        pase("send", agent["id"], "Resume review with follow-up work", cwd=review_path)
        command("just", "start", cwd=repo)
        assert_state(repo, review, review_path, "adopt-review", present=True)
        # A fresh session review confirms completion after the follow-up; no adoption needed.
        review_sessions(repo, review, "adopt-review", sha)
        command("just", "start", cwd=repo)
        assert_state(repo, review, review_path, "adopt-review", present=False)
    finally:
        os.environ["PASEO_CLI"] = real_paseo


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="stilra-cleanup-") as directory:
        private = Path(directory)
        os.environ.pop("PASEO_HOST", None)
        os.environ.pop("PASEO_AGENT_ID", None)
        os.environ.pop("PASEO_WORKSPACE_ID", None)
        os.environ["PASEO_HOME"] = str(private / "daemon")
        os.environ["PASEO_NODE_ENV"] = "development"
        cli = os.environ["PASEO_CLI"]
        assert Path(cli).is_absolute() and shutil.which("paseo") is None
        command(cli, "daemon", "config", "set", "daemon.listen", str(private / "paseo.sock"))
        command(cli, "daemon", "config", "set", "daemon.relay.enabled", "false")
        assert_lead_delivery(private)
        try:
            command(cli, "start", "--timeout", "25")
            exercise(private)
            exercise_adoption(private)
            assert_helper_ownership(private)
        finally:
            command(cli, "daemon", "stop")
        print("Assignment cleanup integration passed")
