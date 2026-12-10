#!/usr/bin/env python3
"""Real allowed/refused cases for the session hooks: lead SessionStart context size.

python3 scripts/hooks/test-workflow-hooks.py   (also run by test-hooks.py)
"""

import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

HOOKS = pathlib.Path(__file__).resolve().parent
ROOT = HOOKS.parents[1]


def git(directory: pathlib.Path, *arguments: str) -> str:
    done = subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@t", *arguments],
        cwd=directory,
        text=True,
        check=True,
        capture_output=True,
    )

    return done.stdout.strip()


def hook(name: str, cwd: pathlib.Path, event: dict | None = None) -> str:
    done = subprocess.run(
        [sys.executable, str(HOOKS / name)],
        input=json.dumps(event or {}),
        text=True,
        capture_output=True,
        cwd=cwd,
        check=True,
    )

    return done.stdout


class Repo(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.repo = pathlib.Path(self.temp.name)
        git(self.repo, "init", "-q", "-b", "lead")

    def tearDown(self):
        self.temp.cleanup()

    def write(self, path: str, text: str) -> pathlib.Path:
        target = self.repo / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

        return target


class LeadSessionStart(Repo):
    def setUp(self):
        super().setUp()
        self.write("docs/workflow/lead.md", "# Lead\n\n## Startup\n\n## Merge\n")

    def context(self) -> str:
        output = hook("reload-instructions.py", self.repo, {"source": "compact"})

        return json.loads(output)["hookSpecificOutput"]["additionalContext"] if output else ""

    def handoff(self, workers: int) -> str:
        rows = "".join(f"- W{n} " + "x" * 300 + "\n" for n in range(workers))

        base = "# Lead handoff\n\n## Base\n- Branch `lead`.\n\n"

        return f"{base}## Workers\n{rows}\n## Next actions\n- go\n"

    def test_small_handoff_is_injected_whole(self):
        text = self.write(".agents/lead-handoff.md", self.handoff(3)).read_text()

        self.assertIn(text, self.context())

    def test_oversized_handoff_stays_under_hook_cap_and_names_omissions(self):
        self.write(".agents/lead-handoff.md", self.handoff(40))
        context = self.context()

        self.assertLessEqual(len(context), 9800)
        self.assertIn("## Base", context)
        self.assertIn("Omitted", context)
        self.assertIn("Workers", context.split("Omitted", 1)[1])

    def test_journal_tail_follows_handoff_within_cap(self):
        self.write(".agents/lead-handoff.md", self.handoff(40))
        rows = "".join(f"- 12-10 06:{n % 60:02d} event {n}\n" for n in range(150))
        self.write(".target/lead/journal.md", rows)
        context = self.context()

        self.assertLessEqual(len(context), 9800)
        self.assertTrue(context.rstrip().endswith("event 149"))
        self.assertNotIn("event 0\n", context)

    def test_worker_sessions_get_nothing(self):
        self.write(".agents/lead-handoff.md", self.handoff(1))
        self.write(".target/worker/brief", "- [ ] item\n")

        self.assertEqual(self.context(), "")


class WorkerDoneNeedsGate(Repo):
    """A `done` handoff on a pushed, clean, fully ticked HEAD still needs a lint pass."""

    def setUp(self):
        super().setUp()
        remote = self.repo / "remote.git"
        git(self.repo, "init", "-q", "--bare", str(remote))
        self.write(".gitignore", ".target/\nremote.git/\n")
        git(self.repo, "add", ".gitignore")
        git(self.repo, "commit", "-q", "-m", "work")
        git(self.repo, "remote", "add", "origin", str(remote))
        git(self.repo, "push", "-q", "-u", "origin", "lead")
        self.brief = self.write(".target/worker/brief", "- [x] item\n")
        self.write(".target/worker/handoff", f"done {git(self.repo, 'rev-parse', 'HEAD')}\n")

    def reason(self) -> str:
        output = hook("worker-stop-guard.py", self.repo)

        return json.loads(output)["reason"] if output.strip() else ""

    def test_done_without_lint_pass_blocks(self):
        self.assertIn("No lint pass recorded", self.reason())

    def test_done_with_lint_pass_of_this_tree_stops(self):
        tree = git(self.repo, "rev-parse", "HEAD^{tree}")
        self.write(f".target/gate-cache/lint-pass-{tree[:32]}", json.dumps({"tree": tree}))

        self.assertEqual(self.reason(), "")

    def test_lint_pass_of_another_tree_blocks(self):
        self.write(".target/gate-cache/lint-pass-x", json.dumps({"tree": "0" * 40}))

        self.assertIn("No lint pass recorded", self.reason())

    def test_waived_gates_stop(self):
        self.brief.write_text("- [x] item\n- [~] gates: no nix in this container\n")

        self.assertEqual(self.reason(), "")

    def test_waiting_on_lead_reply_stops(self):
        self.brief.write_text("- [ ] item\n")
        self.write(".target/worker/handoff", "waiting: asked lead about owned path X\n")

        self.assertEqual(self.reason(), "")

    def test_bare_waiting_blocks(self):
        self.write(".target/worker/handoff", "waiting:\n")

        self.assertIn("must start with", self.reason())

    def test_missing_handoff_refusal_is_short(self):
        (self.repo / ".target/worker/handoff").unlink()
        reason = self.reason()

        self.assertIn("waiting:", reason)
        self.assertLess(len(reason), 300)

    def test_unpushed_head_names_the_push(self):
        self.write("b.txt", "b\n")
        git(self.repo, "add", "b.txt")
        git(self.repo, "commit", "-q", "-m", "more")
        head = git(self.repo, "rev-parse", "HEAD")
        self.write(".target/worker/handoff", f"done {head}\n")

        self.assertIn("git push -u origin HEAD", self.reason())

    def test_stale_handoff_sha_names_the_fix(self):
        self.write("b.txt", "b\n")
        git(self.repo, "add", "b.txt")
        git(self.repo, "commit", "-q", "-m", "more")
        git(self.repo, "push", "-q")

        self.assertIn("write `done ", self.reason())


class LeadStopPush(Repo):
    """Unpushed commits stop the lead only when it can push them."""

    def setUp(self):
        super().setUp()
        remote = self.repo / "remote.git"
        git(self.repo, "init", "-q", "--bare", str(remote))
        self.write(".gitignore", "remote.git/\n.target/\n")
        self.write(".agents/lead-handoff.md", "# H\n\n## Base\n- Branch `lead`.\n")
        git(self.repo, "add", ".")
        git(self.repo, "commit", "-q", "-m", "handoff")
        git(self.repo, "remote", "add", "origin", str(remote))
        git(self.repo, "push", "-q", "-u", "origin", "lead")

    def reason(self) -> str:
        output = hook("lead-stop-guard.py", self.repo)

        return json.loads(output)["reason"] if output.strip() else ""

    def test_clean_pushed_state_stops(self):
        self.assertEqual(self.reason(), "")

    def test_unpushed_handoff_commit_names_the_push(self):
        self.write(".agents/lead-handoff.md", "# H\n\n## Base\n- Branch `lead`.\n- x\n")
        git(self.repo, "commit", "-qam", "update")

        self.assertIn("git push origin HEAD", self.reason())

    def test_running_merge_script_lets_the_turn_end(self):
        self.write(".agents/lead-handoff.md", "# H\n\n## Base\n- Branch `lead`.\n- x\n")
        git(self.repo, "commit", "-qam", "update")
        merge = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(30)", "lead_merge.py"]
        )

        try:
            self.assertEqual(self.reason(), "")
        finally:
            merge.kill()
            merge.wait()

    def test_behind_upstream_is_not_a_push_problem(self):
        self.write("c.txt", "c\n")
        git(self.repo, "add", "c.txt")
        git(self.repo, "commit", "-q", "-m", "ahead")
        git(self.repo, "push", "-q")
        git(self.repo, "reset", "-q", "--hard", "HEAD~1")

        self.assertEqual(self.reason(), "")


class DispatchGuard(Repo):
    """create_session with a pushed SHA must still carry the lead.md dispatch fields."""

    def setUp(self):
        super().setUp()
        remote = self.repo / "remote.git"
        git(self.repo, "init", "-q", "--bare", str(remote))
        self.write("a.txt", "a\n")
        git(self.repo, "add", "a.txt")
        git(self.repo, "commit", "-q", "-m", "base")
        git(self.repo, "remote", "add", "origin", str(remote))
        git(self.repo, "push", "-q", "-u", "origin", "lead")
        self.write(".agents/lead-handoff.md", "## Base\n- Models: worker `vendor-tier-latest`\n")
        self.good = {
            "source_revision": git(self.repo, "rev-parse", "HEAD"),
            "outcome_branch": "worker/x",
            "model": "vendor-tier-latest",
            "permission_mode": "auto",
            "effort": "medium",
            "tags": ["stilra-perf"],
            "prompt": "goal: g\nacceptance: [a]\n",
        }

    def reason(self, **changes) -> str:
        event = {"tool_input": {**self.good, **changes}}
        output = hook("session-revision-guard.py", self.repo, event)

        if not output:
            return ""

        result = json.loads(output)["hookSpecificOutput"]

        return result.get("permissionDecisionReason") or result.get("additionalContext", "")

    def test_complete_dispatch_is_allowed(self):
        self.assertEqual(self.reason(), "")

    def test_alias_model_inherited_mode_and_missing_tag_are_refused(self):
        reason = self.reason(model="sonnet", permission_mode=None, tags=[])

        self.assertIn("not an exact ID", reason)
        self.assertIn("permission_mode", reason)
        self.assertIn("stilra-perf", reason)

    def test_model_not_resolved_in_handoff_is_refused(self):
        self.assertIn("`- Models` line", self.reason(model="vendor-tier-older"))

    def test_effort_above_medium_or_inherited_is_refused(self):
        self.assertIn("effort", self.reason(effort="high"))
        self.assertIn("effort", self.reason(effort=None))
        self.assertEqual(self.reason(effort="low"), "")

    def test_missing_outcome_branch_is_refused(self):
        self.assertIn("outcome_branch", self.reason(outcome_branch=""))

    def test_prompt_without_acceptance_is_refused(self):
        self.assertIn("acceptance:", self.reason(prompt="goal: g\nfix it\n"))

    def test_long_or_boilerplate_brief_is_allowed_with_advice(self):
        prompt = "goal: g\nacceptance: [a]\nreply env dead; never just gate --changed\n"
        reason = self.reason(prompt=prompt + "x" * 4000)

        self.assertIn("B (> 4000)", reason)
        self.assertIn("env dead, never just gate", reason)

    def test_unpushed_revision_is_still_refused_first(self):
        self.assertIn("is not a commit", self.reason(source_revision="a" * 40))


if __name__ == "__main__":
    unittest.main()
