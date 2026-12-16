"""Exercise real command output, failures, signals and concurrent timing append."""

import concurrent.futures
import json
import os
import signal
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
RUN = ROOT / "tools/scripts/dev/run"


class CommandMetrics(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="stilra-metrics-")
        self.addCleanup(self.temporary.cleanup)
        self.target = Path(self.temporary.name)
        self.environment = os.environ | {"CARGO_TARGET_DIR": str(self.target)}

    def invoke(self, name, program, *flags):
        return subprocess.run(
            [
                sys.executable,
                str(RUN),
                *flags,
                name,
                "--",
                sys.executable,
                "-c",
                program,
            ],
            env=self.environment,
            text=True,
            capture_output=True,
            check=False,
        )

    def rows(self):
        return [
            json.loads(line)
            for line in (self.target / "logs/command-metrics.jsonl")
            .read_text()
            .splitlines()
        ]

    def test_live_output_is_not_duplicated_and_failure_propagates(self):
        marker = "test result: ok. 1 passed; 0 failed; 0 ignored;"
        result = self.invoke(
            "failure", f"print({marker!r}); raise SystemExit(23)", "--tee"
        )
        self.assertEqual(result.returncode, 23, result.stderr)
        self.assertEqual(result.stdout.count(marker), 1)
        self.assertEqual((self.target / "logs/failure.log").read_text(), marker + "\n")
        self.assertEqual(self.rows()[0]["exit_code"], 23)

    def test_normal_digest_and_tail_remain_available(self):
        result = self.invoke("tail", "print('first'); print('last')", "--tail", "1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("last\n", result.stdout)
        self.assertNotIn("first\n", result.stdout)
        self.assertEqual(self.rows()[0]["exit_code"], 0)

    def test_signals_and_launch_errors_are_not_successes(self):
        result = self.invoke(
            "signal", "import os, signal; os.kill(os.getpid(), signal.SIGTERM)", "--tee"
        )
        self.assertEqual(result.returncode, 143, result.stderr)
        missing = subprocess.run(
            [sys.executable, str(RUN), "missing", "--", str(self.target / "absent")],
            env=self.environment,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(missing.returncode, 127)
        self.assertEqual([row["exit_code"] for row in self.rows()], [-15, 127])

    def test_parallel_records_are_complete_and_summarizable(self):
        def run(index):
            return self.invoke(f"child-{index}", "print('ready')", "--tee")

        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            results = list(pool.map(run, range(8)))
        self.assertTrue(all(result.returncode == 0 for result in results))
        rows = self.rows()
        self.assertEqual(
            {row["phase"] for row in rows}, {f"child-{index}" for index in range(8)}
        )
        self.assertTrue(
            all(
                row["wall_seconds"] > 0 and row["child_peak_rss_kib"] > 0
                for row in rows
            )
        )
        summary = self.target / "summary.md"
        result = subprocess.run(
            [
                sys.executable,
                str(ROOT / "tools/scripts/checks/ci-summary.py"),
                str(self.target / "logs/command-metrics.jsonl"),
            ],
            env=self.environment | {"GITHUB_STEP_SUMMARY": str(summary)},
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(summary.read_text(), result.stdout)
        self.assertIn("not simultaneous aggregate memory", result.stdout)

    def test_closed_live_pipe_keeps_the_complete_log_and_child_status(self):
        program = "import sys; sys.stdout.buffer.write(b'x' * 262144); sys.exit(23)"
        with subprocess.Popen(
            [
                sys.executable,
                str(RUN),
                "--tee",
                "pipe",
                "--",
                sys.executable,
                "-c",
                program,
            ],
            env=self.environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as process:
            process.stdout.close()
            self.assertEqual(process.wait(timeout=10), 23)
            self.assertEqual(process.stderr.read(), b"")
        self.assertEqual((self.target / "logs/pipe.log").read_bytes(), b"x" * 262144)
        self.assertEqual(self.rows()[0]["exit_code"], 23)

    def test_cancellation_reaches_and_reaps_the_process_group(self):
        for requested in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=requested):
                name = f"cancel-{requested}"
                marker = self.target / name
                grandchild = (
                    "import signal, sys, time; from pathlib import Path; "
                    f"marker = Path({str(marker)!r}); "
                    "signal.signal(signal.SIGINT, lambda sig, _: (marker.write_text(str(sig)), sys.exit(0))); "
                    "signal.signal(signal.SIGTERM, lambda sig, _: (marker.write_text(str(sig)), sys.exit(0))); "
                    "print('ready', flush=True); time.sleep(30)"
                )
                program = f"""import signal, subprocess, sys, time
child = subprocess.Popen([sys.executable, '-c', {grandchild!r}], stdout=subprocess.PIPE)
def stop(sig, _):
    child.wait(timeout=3)
    sys.exit(0)
signal.signal(signal.SIGINT, stop)
signal.signal(signal.SIGTERM, stop)
assert child.stdout.readline() == b'ready\\n'
print('ready', flush=True)
time.sleep(30)
"""
                with subprocess.Popen(
                    [
                        sys.executable,
                        str(RUN),
                        "--tee",
                        name,
                        "--",
                        sys.executable,
                        "-c",
                        program,
                    ],
                    env=self.environment,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                ) as process:
                    self.assertEqual(process.stdout.readline(), b"ready\n")
                    process.send_signal(requested)
                    _, errors = process.communicate(timeout=10)
                    self.assertEqual(process.returncode, 128 + requested, errors)
                self.assertEqual(marker.read_text(), str(requested))
                self.assertEqual(self.rows()[-1]["exit_code"], -requested)

    def test_cancellation_escalates_when_the_child_ignores_termination(self):
        program = (
            "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); "
            "print('ready', flush=True); time.sleep(30)"
        )
        with subprocess.Popen(
            [
                sys.executable,
                str(RUN),
                "--tee",
                "ignored",
                "--",
                sys.executable,
                "-c",
                program,
            ],
            env=self.environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as process:
            self.assertEqual(process.stdout.readline(), b"ready\n")
            process.terminate()
            _, errors = process.communicate(timeout=8)
            self.assertEqual(process.returncode, 137, errors)
        self.assertEqual(self.rows()[0]["exit_code"], -signal.SIGKILL)


if __name__ == "__main__":
    unittest.main()
