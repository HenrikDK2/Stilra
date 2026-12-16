import contextlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import session_diagnostics as diagnostics


class Machine:
    def __init__(self, *results):
        self.results = iter(results)
        self.calls = []

    def execute(self, command, **options):
        self.calls.append((command, options))
        result = next(self.results)
        if isinstance(result, Exception):
            raise result
        return result


class SessionDiagnosticsTests(unittest.TestCase):
    def wait(self, machine):
        with contextlib.redirect_stdout(io.StringIO()):
            diagnostics.wait_for_event(
                machine,
                "expected event",
                ("SYSLOG_IDENTIFIER=stilra-greeter",),
                "/reader",
                ("/python", "/collector"),
            )

    def test_success_performs_only_the_original_wait(self):
        machine = Machine((0, "matched"))
        self.wait(machine)
        self.assertEqual(len(machine.calls), 1)
        command, options = machine.calls[0]
        self.assertIn("timeout 90s /reader", command)
        self.assertEqual(options["timeout"].total_seconds(), 120)

    def test_nonzero_collector_cannot_replace_the_original_assertion(self):
        machine = Machine((1, "original journal"), (124, "collector timed out"))
        with self.assertRaises(AssertionError) as caught:
            self.wait(machine)
        self.assertEqual(
            str(caught.exception), "missing journal event expected event:\noriginal journal"
        )
        self.assertEqual(len(machine.calls), 2)
        command, options = machine.calls[1]
        self.assertIn("timeout --kill-after=2s 20s /python /collector", command)
        self.assertEqual(options["timeout"].total_seconds(), 25)

    def test_collector_exception_cannot_replace_the_original_assertion(self):
        machine = Machine((1, "original journal"), OSError("collector unavailable"))
        with self.assertRaises(AssertionError) as caught:
            self.wait(machine)
        self.assertEqual(
            str(caught.exception), "missing journal event expected event:\noriginal journal"
        )

    def test_wait_exception_is_preserved_when_collection_also_fails(self):
        original = TimeoutError("original wait failure")
        machine = Machine(original, OSError("collector unavailable"))
        with self.assertRaises(TimeoutError) as caught:
            self.wait(machine)
        self.assertIs(caught.exception, original)
        self.assertEqual(len(machine.calls), 2)

    def test_command_output_is_bounded(self):
        result = diagnostics.run_command(
            [sys.executable, "-c", "import os; os.write(1, b'x' * 131072)"]
        )
        self.assertEqual(len(result["text"]), diagnostics.COMMAND_BYTES)
        self.assertTrue(result["truncated"])

    def test_command_timeout_is_bounded(self):
        result = diagnostics.run_command(
            [sys.executable, "-c", "import time; print('started', flush=True); time.sleep(60)"]
        )
        self.assertEqual(result["status"], 124)
        self.assertIn("started", result["text"])

    def test_process_snapshot_omits_environment_and_arguments_and_limits_threads(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            process = root / "123"
            process.mkdir()
            (process / "comm").write_text("stilra-wm\n")
            (process / "status").write_text("State:\tS (sleeping)\nThreads:\t20\n")
            (process / "environ").write_text("PRIVATE_ENVIRONMENT")
            (process / "cmdline").write_text("PRIVATE_ARGUMENTS")
            for number in range(123, 143):
                thread = process / "task" / str(number)
                thread.mkdir(parents=True)
                for field in ("comm", "wchan", "syscall", "stack"):
                    (thread / field).write_text("sample")
            result = diagnostics.process_state(root, os.getuid())
            self.assertEqual(len(result["processes"][0]["threads"]), diagnostics.MAX_THREADS)
            self.assertTrue(result["processes"][0]["threads_truncated"])
            self.assertNotIn("PRIVATE_", json.dumps(result))

    def test_snapshot_is_saved_before_slow_commands_and_after_each_result(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            path = directory / "session-diagnostics.json"
            observed = []

            def command(_arguments):
                current = json.loads(path.read_text())
                self.assertFalse(current["complete"])
                observed.append(len(current.get("commands", {})))
                return {"status": 1, "text": "unavailable", "truncated": False}

            with (
                patch.object(diagnostics, "process_state", return_value={"processes": []}),
                patch.object(diagnostics, "drm_state", return_value={"connectors": []}),
                patch.object(diagnostics, "run_command", side_effect=command),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                diagnostics.collect(directory)
            self.assertEqual(observed, [0, 1, 2, 3])
            self.assertTrue(json.loads(path.read_text())["complete"])


if __name__ == "__main__":
    unittest.main()
