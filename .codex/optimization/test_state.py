"""Exercise round transitions entirely in memory."""

import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from state import ROLES, apply, fresh, verify_reports
from test_stress_coverage import FIREFOX, MIXED


class Workflow(unittest.TestCase):
    def setUp(self):
        self.state = fresh(1, "base")
        for role in ROLES:
            self.stress(role, "base")

    def stress(self, role, sha):
        self.send(
            role,
            "stress",
            sha=sha,
            run=role + sha,
            reports={"test": "fixture"},
            status=0,
            command="just bench-stress",
            profile="release",
        )

    def test_report_replay(self):
        with tempfile.TemporaryDirectory() as tmp, patch("state.ROOT", Path(tmp)):
            folder = Path(tmp) / "cycle-1/cpu-base-123"
            folder.mkdir(parents=True)
            data = {
                "run.log": "cpu base just bench-stress release\nbench-stress workload 1 s",
                "desktop.md": "Fixture devices and private D-Bus only",
                "stress.md": MIXED,
                "firefox-focus.md": FIREFOX,
                "report.md": "sample",
            }
            event = {
                "action": "stress",
                "cycle": 1,
                "role": "cpu",
                "sha": "base",
                "run": "cycle-1/cpu-base-123",
                "reports": {},
            }
            for name, text in data.items():
                (folder / name).write_text(text)
                event["reports"][name] = hashlib.sha256(text.encode()).hexdigest()
            verify_reports(event)
            with self.assertRaisesRegex(ValueError, "wrong cycle"):
                verify_reports({**event, "role": "gpu"})
            (folder / "stress.md").write_text("edited")
            with self.assertRaisesRegex(ValueError, "changed"):
                verify_reports(event)
            (folder / "stress.md").unlink()
            with self.assertRaisesRegex(ValueError, "missing"):
                verify_reports(event)

    def test_requires_full_stress(self):
        self.state = fresh(1, None)
        self.stress("cpu", "base")
        self.stress("gpu", "base")
        with self.assertRaisesRegex(ValueError, "all three"):
            self.send("cpu", "baseline", sha="base", metrics="samples")
        self.stress("latency", "base")
        self.send("cpu", "baseline", sha="base", metrics="samples")
        self.state["baseline"] = "changed"
        with self.assertRaisesRegex(ValueError, "agent needs"):
            self.send("gpu", "start", base="changed")
        with self.assertRaisesRegex(ValueError, "full release"):
            self.send("gpu", "stress", command="just bench-stress --rounds 0")

    def test_reviewer_must_run_candidate(self):
        self.send("cpu", "start")
        self.stress("cpu", "new")
        with self.assertRaisesRegex(ValueError, "author and reviewer"):
            self.send(
                "cpu",
                "accept",
                reviewer="gpu",
                sha="new",
                metrics="samples",
                gates="results",
            )

    def send(self, role, action, **data):
        event = {
            "cycle": 1,
            "role": role,
            "action": action,
            "time": 0,
            "note": "fixture",
            "base": "base",
            "area": role,
            "technique": "first",
            **data,
        }
        self.state = apply(self.state, event)

    def test_interruption(self):
        self.send("cpu", "start")
        self.send("cpu", "checkpoint", time=1199)
        self.assertEqual(self.state["active"]["cpu"]["deadline"], 1200)
        with self.assertRaisesRegex(ValueError, "expired"):
            self.send("cpu", "accept", time=1201)
        self.send("cpu", "interrupt")
        self.assertEqual(self.state["failures"]["cpu"], 0)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.send("gpu", "start", area="CPU", technique=" First ")

    def test_reset(self):
        self.send("cpu", "start")
        self.send("cpu", "reject")
        self.send("cpu", "start", technique="other")
        with self.assertRaisesRegex(ValueError, "independent"):
            self.send("cpu", "accept", reviewer="cpu")
        self.stress("cpu", "new")
        self.stress("gpu", "new")
        self.send(
            "cpu",
            "accept",
            reviewer="gpu",
            sha="new",
            metrics="samples",
            gates="results",
        )
        self.assertEqual(self.state["baseline"], "new")
        self.assertEqual(self.state["failures"]["cpu"], 0)

    def test_supervisor(self):
        for role in ROLES:
            self.assertFalse(self.state["supervisor"])
            for i in range(3):
                self.send(role, "start", technique=str(i))
                self.send(role, "reject")
            with self.assertRaisesRegex(ValueError, "removed"):
                self.send(role, "start")
        self.assertTrue(self.state["supervisor"])
        self.send("supervisor", "restart", archive="cycle-1", strategy="review")
        self.assertEqual(self.state, fresh(2, "base"))


if __name__ == "__main__":
    unittest.main()
