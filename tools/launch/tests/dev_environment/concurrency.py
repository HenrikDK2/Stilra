"""Publication and lock-lifetime regressions with deterministic command boundaries."""

import os
import signal
import sys
import time
from pathlib import Path

from support import CWD_COMMAND, EnvironmentCase


class Concurrency(EnvironmentCase):
    def test_two_cold_callers_share_one_generation(self):
        children = [self.start(mode="delay") for _ in range(2)]
        results = [self.finish(child) for child in children]
        self.assertEqual([result.returncode for result in results], [0, 0])
        self.assertEqual(results[0].stdout, results[1].stdout)
        self.assertEqual(self.count("print-dev-env"), 1)

    def test_key_change_does_not_delete_a_newer_generation(self):
        older = self.start(mode="delay")
        self.await_event("print-dev-env")
        self.write("nix/a.nix", "42")
        newer = self.start()
        first, second = self.finish(older), self.finish(newer)
        self.assertEqual([first.returncode, second.returncode], [0, 0])
        self.assertTrue(Path(second.stdout.strip()).is_file())
        self.assertEqual(self.success(), second.stdout.strip())
        self.assertEqual(self.count("print-dev-env"), 2)

    def test_caller_execution_does_not_hold_the_preparation_lock(self):
        started = self.root / "caller-started"
        release = self.root / "caller-release"
        code = (
            "from pathlib import Path\nimport time\n"
            f"Path({str(started)!r}).touch()\n"
            f"while not Path({str(release)!r}).exists():\n    time.sleep(.01)\n"
        )
        caller = self.start(
            [sys.executable, "-c", code], DEV_TEST_SHELL_PATH="/no-host-flock"
        )
        deadline = time.monotonic() + 2
        while not started.exists() and time.monotonic() < deadline:
            time.sleep(0.005)
        self.assertTrue(started.exists())
        second = self.finish(self.start(CWD_COMMAND), timeout=2)
        release.touch()
        first = self.finish(caller)
        self.assertEqual([first.returncode, second.returncode], [0, 0])
        self.assertEqual(self.count("print-dev-env"), 1)

    def test_signal_removes_attempt_files_and_releases_the_lock(self):
        child = self.start(mode="hold")
        self.await_event("print-dev-env")
        os.kill(child.pid, signal.SIGTERM)
        result = self.finish(child, timeout=2)
        self.assertNotEqual(result.returncode, 0)
        self.assert_no_attempt_files()
        self.assertEqual(list(self.directory.glob("*.sh")), [])
        self.success()

    def cancel_uncooperative_child(self, mode, action):
        child = self.start(mode=mode)
        self.await_event(action)
        os.kill(child.pid, signal.SIGTERM)
        result = self.finish(child, timeout=2)
        self.assertNotEqual(result.returncode, 0)
        self.assert_no_attempt_files()
        self.assertTrue(all(not event["lock_inherited"] for event in self.events()))
        self.success()

    def test_nix_ignoring_term_cannot_retain_the_lock(self):
        self.cancel_uncooperative_child("ignore-term", "print-dev-env")

    def test_prep_ignoring_term_cannot_retain_the_lock(self):
        self.cancel_uncooperative_child("prep-ignore-term", "prep")

    def test_cancelled_waiter_does_not_wait_for_or_stop_the_owner(self):
        owner = self.start(mode="hold")
        self.await_event("print-dev-env")
        waiter = self.start()
        time.sleep(0.1)
        os.kill(waiter.pid, signal.SIGTERM)
        self.assertNotEqual(self.finish(waiter, timeout=2).returncode, 0)
        self.assertIsNone(owner.poll())
        os.kill(owner.pid, signal.SIGTERM)
        self.finish(owner)
        self.assert_no_attempt_files()
        self.success()
