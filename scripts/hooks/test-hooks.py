#!/usr/bin/env python3
"""Run the Bash PreToolUse hooks against legitimate and dangerous commands.

    python3 scripts/hooks/test-hooks.py

Allowed cases are commands the guard once refused wrongly (a short `sleep; cat`, small
git listings, heredocs that only feed Python); refused cases keep the guard's intent.
"""

import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

HOOKS = pathlib.Path(__file__).resolve().parent
ROOT = HOOKS.parents[1]
GUARDS = ["no-heredoc-patch.py", "token-guard.py"]


def run(command: str, cwd: pathlib.Path = ROOT) -> tuple[int, str]:
    """Return (exit code, stderr) of the first guard that refuses command, else (0, "")."""
    event = json.dumps({"tool_input": {"command": command}, "cwd": str(cwd)})

    for guard in GUARDS:
        done = subprocess.run(
            [sys.executable, str(HOOKS / guard)],
            input=event,
            text=True,
            capture_output=True,
            cwd=cwd,
        )

        if done.returncode:
            return done.returncode, done.stderr

    return 0, ""


def git(directory: pathlib.Path, *arguments: str, stdin: str | None = None) -> None:
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@t", *arguments],
        cwd=directory,
        input=stdin,
        text=True,
        check=True,
        capture_output=True,
    )


class Hooks(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.repo = pathlib.Path(cls.temp.name)
        git(cls.repo, "init", "-q")
        (cls.repo / "small.txt").write_text("one\n")
        git(cls.repo, "add", ".")
        git(cls.repo, "commit", "-q", "-m", "first")
        git(cls.repo, "worktree", "add", "-q", str(cls.repo / "wt"), "-b", "side")
        (cls.repo / "small.txt").write_text("one\ntwo\n")
        stream = "".join(
            f"commit refs/heads/many\ncommitter t <t@t> {i} +0000\ndata {len(m)}\n{m}\n"
            for i in range(400)
            for m in [f"commit message number {i:06d}\n"]
        )
        git(cls.repo, "fast-import", "--quiet", stdin=stream)

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def allowed(self, command, cwd=ROOT):
        code, error = run(command, cwd)
        self.assertEqual(code, 0, f"{command!r} was refused: {error}")

    def refused(self, command, expect, cwd=ROOT):
        code, error = run(command, cwd)
        self.assertEqual(code, 2, f"{command!r} was allowed")
        self.assertIn(expect, error)

    def test_short_status_check_is_allowed(self):
        self.allowed("sleep 1; cat AGENTS.md")

    def test_polling_is_refused_with_replacement(self):
        self.refused("sleep 30", "run_in_background")
        self.refused("while true; do sleep 1; done", "run_in_background")
        self.refused("until test -f x; do sleep 2; done", "run_in_background")
        self.refused("while pgrep wm; do :; done", "run_in_background")

    def test_small_git_output_is_allowed(self):
        self.allowed("git diff", self.repo)
        self.allowed("git worktree list", self.repo)
        self.allowed("git show --stat HEAD", self.repo)
        self.allowed("git branch --list", self.repo)

    def test_piped_or_bounded_git_is_allowed(self):
        self.allowed("git diff | head -20", self.repo)
        self.allowed("git log -5", self.repo)
        self.allowed("git log many..HEAD", self.repo)
        self.allowed("git diff -- small.txt", self.repo)

    def test_loud_cargo_is_refused_with_wrapper(self):
        for command in ("cargo test -p wm", "scripts/dev/dev cargo clippy --workspace; ls"):
            code, message = run(command)
            self.assertEqual(code, 2, command)
            self.assertIn("scripts/dev/run", message)

        code, message = run("nix develop -c cargo fmt --check")
        self.assertEqual(code, 2)
        self.assertIn("scripts/dev/dev cargo", message)

    def test_quiet_or_redirected_cargo_is_allowed(self):
        self.allowed("cargo test --quiet -p wm")
        self.allowed("cargo build -q --locked")
        self.allowed("cargo clippy --workspace > .target/clippy.log 2>&1")
        self.allowed("cargo test -p wm 2>&1 | tail -20")
        self.allowed("scripts/dev/run t -- cargo test -p wm")
        self.allowed("cargo fmt --all")
        self.allowed(
            "git commit -m 'Guard\n\nnix develop -c cargo test is refused\ncargo test -p wm' -- a"
        )

    def test_large_git_output_is_refused_with_command(self):
        self.refused("git log many", "git log --oneline -20", self.repo)
        self.refused("git log --oneline many", "git log --oneline -20", self.repo)
        big = self.repo / "big.txt"
        big.write_text("x\n" * 20000)
        git(self.repo, "add", "-N", "big.txt")
        self.refused("git diff", "git diff --stat", self.repo)
        self.allowed("git diff --stat", self.repo)
        git(self.repo, "rm", "-q", "--cached", "big.txt")
        big.unlink()

    def test_unmeasurable_git_options_are_not_executed(self):
        self.allowed("git diff --output=/tmp/hook-test-should-not-exist", self.repo)
        self.assertFalse(pathlib.Path("/tmp/hook-test-should-not-exist").exists())

    def test_whole_long_file_is_refused_with_command(self):
        self.refused(
            "wc -l scripts/hooks/test-hooks.py; cat scripts/hooks/test-hooks.py",
            "scripts/dev/read.py",
            ROOT,
        )
        self.refused(
            "wc -l scripts/hooks/test-hooks.py; cat scripts/hooks/test-hooks.py",
            "scripts/dev/explore.py",
            ROOT,
        )
        self.allowed("cat packages/wm/wm/src/main.rs | head -20")
        self.allowed("cat packages/wm/wm/src/main.rs # allow-read")

    def test_reads_feeding_a_filter_are_allowed(self):
        self.allowed("cat docs/behavior/behavior-config.md | rg -c Config")

    def test_heredoc_that_only_feeds_python_is_allowed(self):
        self.allowed("python3 -I - <<'EOF'\nprint(open('AGENTS.md').read()[:20])\nEOF")
        self.allowed("python3 - <<'EOF'\nimport json\nprint(json.dumps({'a': 1}))\nEOF")
        self.allowed("cat <<'EOF' | jq .\n{\"a\": 1}\nEOF")
        self.allowed("cat > /dev/null <<'EOF'\nignored\nEOF")
        self.allowed("python3 -I - <<'EOF'\nprint(open('writes.txt', 'r').read())\nEOF")

    def test_heredoc_into_agent_state_or_scratchpad_is_allowed(self):
        self.allowed("cat > .target/worker/brief <<'EOF'\n- [ ] item\nEOF")
        self.allowed("cat > /tmp/claude-0/s/1/scratchpad/note.txt <<'EOF'\nx\nEOF")
        self.refused("cat > .target/../src/lib.rs <<'EOF'\nx\nEOF", "lib.rs", ROOT)
        self.refused("cat > src/target/x.rs <<'EOF'\nx\nEOF", "x.rs", ROOT)

    def test_heredoc_that_writes_a_file_is_refused_with_replacement(self):
        self.refused("cat > notes.txt <<'EOF'\nhello\nEOF", "Edit/Write", ROOT)
        self.refused("cat >> notes.txt <<'EOF'\nhello\nEOF", "notes.txt", ROOT)
        self.refused("tee notes.txt <<'EOF'\nhello\nEOF", "Edit/Write", ROOT)
        self.refused("cat <<'EOF' > notes.txt\nhello\nEOF", "notes.txt", ROOT)
        self.refused(
            "python3 -I - <<'EOF'\nfrom pathlib import Path\nPath('a').write_text('b')\nEOF",
            "Edit/Write",
            ROOT,
        )
        self.refused("python3 - <<'EOF'\nopen('a.txt', 'w').write('b')\nEOF", "Edit/Write", ROOT)


def lead_guard(cwd: pathlib.Path) -> str:
    """Return the lead stop guard's block reason in cwd, or ""."""
    done = subprocess.run(
        [sys.executable, str(HOOKS / "lead-stop-guard.py")],
        input="{}",
        text=True,
        capture_output=True,
        cwd=cwd,
        check=True,
    )

    return json.loads(done.stdout)["reason"] if done.stdout.strip() else ""


class LeadGuard(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.repo = pathlib.Path(self.temp.name)
        git(self.repo, "init", "-q", "-b", "lead")
        (self.repo / ".agents").mkdir()
        self.handoff = self.repo / ".agents/lead-handoff.md"
        self.handoff.write_text("# Lead handoff\n\n## Base\n- Branch `lead`.\n\n## Workers\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "handoff")

    def tearDown(self):
        self.temp.cleanup()

    def test_current_handoff_passes(self):
        self.assertEqual(lead_guard(self.repo), "")

    def test_commit_after_handoff_blocks_until_updated(self):
        (self.repo / "work.txt").write_text("merged\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "merge worker")
        self.assertIn("landed after", lead_guard(self.repo))
        self.handoff.write_text(self.handoff.read_text() + "- merged worker\n")
        self.assertIn("Commit and push", lead_guard(self.repo))
        git(self.repo, "commit", "-q", "-am", "update handoff")
        self.assertEqual(lead_guard(self.repo), "")

    def test_agents_only_commits_need_no_handoff_update(self):
        (self.repo / ".agents/plan.md").write_text("plan\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "plan")
        self.assertEqual(lead_guard(self.repo), "")
        (self.repo / "work.txt").write_text("merged\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "merge worker")
        self.assertIn("2 commit(s) landed after", lead_guard(self.repo))

    def test_live_gating_pid_allows_stop_until_it_exits(self):
        (self.repo / "work.txt").write_text("merged\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "merge worker")
        gating = self.repo / ".target/lead/gating"
        gating.parent.mkdir(parents=True)
        job = subprocess.Popen(["sleep", "30"])

        try:
            gating.write_text(f"{job.pid}\n")
            self.assertEqual(lead_guard(self.repo), "")
        finally:
            job.kill()
            job.wait()

        self.assertIn("landed after", lead_guard(self.repo))

    def test_other_branches_and_workers_are_ignored(self):
        git(self.repo, "checkout", "-q", "-b", "worker")
        (self.repo / "work.txt").write_text("worker\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "worker change")
        self.assertEqual(lead_guard(self.repo), "")
        git(self.repo, "checkout", "-q", "lead")
        (self.repo / ".target/worker").mkdir(parents=True)
        (self.repo / ".target/worker/brief").write_text("- [ ] item\n")
        self.handoff.write_text("edited\n## Base\n`lead`\n")
        self.assertEqual(lead_guard(self.repo), "")


class CompactFocus(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.repo = pathlib.Path(self.temp.name)
        git(self.repo, "init", "-q", "-b", "lead")
        (self.repo / ".agents").mkdir()
        (self.repo / ".agents/lead-handoff.md").write_text("## Base\n- Branch `lead`.\n\n## X\n")

    def tearDown(self):
        self.temp.cleanup()

    def focus(self) -> str:
        done = subprocess.run(
            [sys.executable, str(HOOKS / "compact-focus.py")],
            input="{}",
            text=True,
            capture_output=True,
            cwd=self.repo,
            check=True,
        )

        return done.stdout

    def test_lead_branch_gets_lead_rules(self):
        self.assertIn("worker table", self.focus())

    def test_worker_gets_worker_rules(self):
        (self.repo / ".target/worker").mkdir(parents=True)
        (self.repo / ".target/worker/brief").write_text("- [ ] item\n")
        self.assertIn("acceptance items", self.focus())

    def test_other_sessions_get_nothing(self):
        git(self.repo, "checkout", "-q", "-b", "other")
        self.assertEqual(self.focus(), "")


class WorkerGuard(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.repo = pathlib.Path(self.temp.name)
        git(self.repo, "init", "-q")
        (self.repo / ".target/worker").mkdir(parents=True)
        (self.repo / ".target/worker/brief").write_text("- [ ] item\n")

    def tearDown(self):
        self.temp.cleanup()

    def guard(self) -> str:
        done = subprocess.run(
            [sys.executable, str(HOOKS / "worker-stop-guard.py")],
            input="{}",
            text=True,
            capture_output=True,
            cwd=self.repo,
            check=True,
        )

        return json.loads(done.stdout)["reason"] if done.stdout.strip() else ""

    def test_unfinished_brief_blocks(self):
        self.assertIn("Brief open:", self.guard())

    def test_refusal_lists_only_open_items(self):
        (self.repo / ".target/worker/brief").write_text("- [x] shipped\n- [ ] item\n")
        reason = self.guard()

        self.assertIn("- [ ] item", reason)
        self.assertNotIn("shipped", reason)

    def test_live_background_job_refuses_idle_wait_and_names_foreground_wait(self):
        waiting = self.repo / ".target/worker/waiting"
        job = subprocess.Popen(["sleep", "30"])

        try:
            waiting.write_text(f"{job.pid}\n")
            self.assertIn(f"tail --pid={job.pid}", self.guard())
        finally:
            job.kill()
            job.wait()

        self.assertIn("Brief open:", self.guard())


def load_tests(loader, tests, pattern):
    """Also run the cases kept in the sibling test-*.py files."""
    for name in ("test-workflow-hooks.py", "test-worker-guards.py", "test-guard-advice.py"):
        module_name = name[:-3].replace("-", "_")
        spec = importlib.util.spec_from_file_location(module_name, HOOKS / name)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        tests.addTests(loader.loadTestsFromModule(module))

    return tests


if __name__ == "__main__":
    unittest.main()
