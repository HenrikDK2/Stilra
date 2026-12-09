#!/usr/bin/env python3
"""Real allowed/refused cases for the worker guards: message size, commit form, heredoc
and polling refusals.

python3 scripts/hooks/test-worker-guards.py   (also run by test-hooks.py)
"""

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

HOOKS = pathlib.Path(__file__).resolve().parent


def run(name: str, cwd: pathlib.Path, event: dict, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        [sys.executable, str(HOOKS / name), *args],
        input=json.dumps(event),
        text=True,
        capture_output=True,
        cwd=cwd,
        check=False,
    )


class Repo(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.repo = pathlib.Path(self.temp.name)
        subprocess.run(["git", "init", "-q", "-b", "w"], cwd=self.repo, check=True)

    def tearDown(self):
        self.temp.cleanup()

    def brief(self):
        target = self.repo / ".target/worker/brief"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("- [ ] item\n", encoding="utf-8")


class MessageSize(Repo):
    def reason(self, message: str) -> str:
        done = run("message-size-guard.py", self.repo, {"tool_input": {"message": message}})

        if not done.stdout.strip():
            return ""

        return json.loads(done.stdout)["hookSpecificOutput"]["permissionDecisionReason"]

    def test_long_worker_message_is_refused_with_size(self):
        self.brief()

        self.assertIn("Message is 601 B", self.reason("x" * 601))

    def test_short_worker_message_passes(self):
        self.brief()

        self.assertEqual(self.reason("x" * 600), "")

    def test_lead_without_brief_is_not_limited(self):
        self.assertEqual(self.reason("x" * 5000), "")


class Bash(Repo):
    def blocked(self, command: str) -> str:
        done = run("token-guard.py", self.repo, {"tool_input": {"command": command}})

        return done.stderr if done.returncode == 2 else ""


class CommitForm(Bash):
    def test_worker_commit_without_paths_is_refused(self):
        self.brief()

        self.assertIn("commit named paths", self.blocked('git add a && git commit -m "x"'))
        self.assertIn("commit named paths", self.blocked("git commit -am x"))

    def test_worker_commit_with_paths_amend_empty_or_merge_passes(self):
        self.brief()

        for command in (
            'git commit -m "x; y" -- a.py b.md',
            "git commit -q -F - -- a.py <<'EOF'\nmsg\nEOF",
            "git commit --amend --no-edit",
            "git commit --allow-empty -F msg.txt",
            "git commit --no-edit",
        ):
            self.assertEqual(self.blocked(command), "", command)

    def test_lead_commit_without_paths_passes(self):
        self.assertEqual(self.blocked('git commit -m "x"'), "")


class RoadmapLine(Repo):
    def refused(self, message: str) -> bool:
        path = self.repo / "MSG"
        path.write_text(message, encoding="utf-8")

        return run("commit-msg", self.repo, {}, str(path)).returncode != 0

    def test_worker_message_without_roadmap_is_refused(self):
        self.brief()

        self.assertTrue(self.refused("fix: x\n\nbody\n"))
        self.assertFalse(self.refused("fix: x\n\nroadmap: none (workflow)\n"))
        self.assertFalse(self.refused("Merge remote-tracking branch 'origin/main'\n"))

    def test_lead_message_without_roadmap_passes_and_attribution_is_stripped(self):
        trailer = "-".join(["Co", "Authored", "By"]) + ": A <a@b>"
        self.assertFalse(self.refused(f"lead: x\n\n{trailer}\n"))
        self.assertEqual((self.repo / "MSG").read_text(encoding="utf-8"), "lead: x\n")


class Polling(Bash):
    def test_prose_mentioning_loops_is_not_polling(self):
        for command in (
            'git commit -m "wait until the gate is done\n\nbody" -- a.py',
            "cat >> .target/notes.md <<'EOF'\nretry until lint passes, do not sleep 30\nEOF",
            "git commit -F - -- a.py <<'EOF'\nloop until x; do y\nEOF",
        ):
            self.assertEqual(self.blocked(command), "", command)

    def test_real_loops_still_refused_and_point_to_waiting_file(self):
        reason = self.blocked("until test -f x; do sleep 2; done")

        self.assertIn(".target/worker/waiting", reason)
        self.assertNotIn("Monitor", reason)
        self.assertIn("run_in_background", self.blocked("sleep 30 <<'EOF'\nx\nEOF"))


class HeredocRefusal(Repo):
    def test_refusal_is_short_and_names_the_tools(self):
        command = "cat > src/a.rs <<'EOF'\nfn main() {}\nEOF"
        done = run("no-heredoc-patch.py", self.repo, {"tool_input": {"command": command}})

        self.assertEqual(done.returncode, 2)
        self.assertIn("Edit/Write", done.stderr)
        self.assertLessEqual(len(done.stderr.encode()), 200)


class DevShellNixPrep(Repo):
    """scripts/dev/dev runs cloud-nix-prep once when nix cannot download inputs."""

    def setUp(self):
        super().setUp()
        root = HOOKS.parents[1]

        for name in (
            "flake.nix",
            "flake.lock",
            "scripts/dev/mold-linker",
            "nix/a.nix",
            "scripts/journey/minimize_client.c",
        ):
            (self.repo / name).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / name).write_text(name, encoding="utf-8")

        (self.repo / "scripts/dev/dev").write_bytes((root / "scripts/dev/dev").read_bytes())
        (self.repo / "scripts/dev/dev").chmod(0o755)
        bin_dir = self.repo / "bin"
        bin_dir.mkdir()
        self.script(
            bin_dir / "nix",
            '[ -f "$MARK" ] && { echo "export DEMO=ok"; exit 0; }\n'
            'echo "error: HTTP error 403" >&2; exit 1',
        )
        self.prep = self.script(self.repo / "prep", 'touch "$MARK"')
        self.env = {
            "PATH": f"{bin_dir}:/usr/bin:/bin",
            "MARK": str(self.repo / "mark"),
            "STILRA_NIX_PREP": str(self.prep),
            "HOME": str(self.repo),
        }

    def script(self, path: pathlib.Path, body: str) -> pathlib.Path:
        path.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
        path.chmod(0o755)

        return path

    def dev(self) -> subprocess.CompletedProcess:
        return subprocess.run(
            [str(self.repo / "scripts/dev/dev"), "sh", "-c", "echo $DEMO"],
            cwd=self.repo,
            env=self.env,
            text=True,
            capture_output=True,
        )

    def test_download_failure_runs_prep_and_retries(self):
        done = self.dev()

        self.assertEqual(done.stdout.strip(), "ok", done.stderr)
        self.assertIn("running cloud-nix-prep", done.stderr)

    def test_failing_prep_reports_blocked_once(self):
        self.script(self.prep, "exit 1")
        done = self.dev()

        self.assertEqual(done.returncode, 1)
        self.assertEqual(done.stderr.count("running cloud-nix-prep"), 1)
        self.assertIn("message the lead as blocked", done.stderr)


if __name__ == "__main__":
    unittest.main()
