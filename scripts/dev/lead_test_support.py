"""Shared fixtures for the lead tool tests: throwaway lead/origin repositories."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

DEV = Path(__file__).resolve().parent
REPO = DEV.parents[1]
HANDOFF = (
    "# Lead handoff\n\n## Base\n- Branch `main`\n\n## Workers\n- old line\n\n"
    "## Next actions\n0. go\n"
)


def git(cwd, *args):
    done = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    assert done.returncode == 0, done.stderr

    return done.stdout.strip()


class Sandbox(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.origin = self.tmp / "origin.git"
        self.lead = self.tmp / "lead"
        git(self.tmp, "init", "-q", "--bare", "-b", "main", str(self.origin))
        git(self.tmp, "clone", "-q", str(self.origin), str(self.lead))

        for key, value in (("user.email", "t@t"), ("user.name", "t")):
            git(self.lead, "config", key, value)

        (self.lead / ".agents").mkdir()
        (self.lead / ".agents/lead-handoff.md").write_text(HANDOFF)
        (self.lead / "a.txt").write_text("base\n")
        (self.lead / ".gitignore").write_text("/.target/\n")
        (self.lead / "scripts/checks").mkdir(parents=True)
        shutil.copy(REPO / "scripts/checks/check-context-budget.py", self.lead / "scripts/checks")
        (self.lead / "docs/workflow").mkdir(parents=True)

        for name in ("AGENTS.md", "docs/workflow/worker.md", "docs/workflow/lead.md"):
            (self.lead / name).write_text("x\n")

        git(self.lead, "add", "-A")
        git(self.lead, "commit", "-q", "-m", "base")
        git(self.lead, "push", "-q", "origin", "main")

    def worker(self, name, path, text, message, date=None):
        git(self.lead, "checkout", "-q", "-b", name, "main")
        (self.lead / path).write_text(text)
        git(self.lead, "add", "-A")
        args = ["commit", "-q", "-m", message] + ([f"--date={date}"] if date else [])
        env = {**os.environ, "GIT_COMMITTER_DATE": date} if date else None
        subprocess.run(["git", *args], cwd=self.lead, check=True, env=env)
        git(self.lead, "push", "-q", "origin", name)
        git(self.lead, "checkout", "-q", "main")
        git(self.lead, "branch", "-q", "-D", name)

    def run_tool(self, script, *args, gate="true", **extra):
        env = {**os.environ, "STILRA_MERGE_GATE": gate, **extra}

        return subprocess.run(
            [sys.executable, str(DEV / script), *args],
            cwd=self.lead,
            capture_output=True,
            text=True,
            env=env,
        )
