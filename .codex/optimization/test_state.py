"""Exercise round transitions entirely in memory."""

import unittest

from state import ROLES, apply, fresh


class Workflow(unittest.TestCase):
    def setUp(self):
        self.state = fresh(1, "base")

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
